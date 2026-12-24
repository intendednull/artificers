//! Live-1 + Lab-1 integration, security/fuzzing, benchmark, and INV-2 determinism suite:
//! - Live-1: `tick_multi` rotating seat order, `Needs::All`, `MatchMode::Live`, §2.2 tick rules
//!   (36t recovery, spell CDs from the shared price curve + 900 legacy opening, 300/480
//!   swift CD, hover recharge after 24t at 65/s grounded / 20/s airborne, 120t status DoT +
//!   20-HP contact cap window, S/M/L sudden death 90/120/150s + 30t warning + 8/12/16px every
//!   180t, immediate death & win checks), deterministic `LIVE_CELL_BUDGET` rotating chunk scan,
//!   per-seat projectile share (`RejectReason::BodyCap`).
//! - Lab-1: dynamic `add_seat` / `remove_seat` with slot reuse & immediate body/stroke cleanup,
//!   `respawn_ok` / `respawn_snap` / `respawn_spots` / `respawn_fallback` (`40 → 20 → 8` px
//!   relaxation + all-lava guarantee), instant Open Sandbox respawn, per-seat Sandbox ops,
//!   `SandboxOp::Control` refusal in open sessions.
//! - Security: hardened untrusted `Sim::restore` + deterministic 50,000-iteration mutation fuzzer
//!   (0 panics; every accepted mutation satisfies INV-4/5/8 and survives 600 random ticks).
//! - Measurements (`#[ignore]`): S/M/L 2/4/6-seat Live Trial tick benchmarks + compressed
//!   `miniz_oxide` snapshot size & serialize/restore timings.

use std::sync::Arc;
use std::time::Instant;

use sim::{
    Act, ArtificerId, Calamity, LIVE_CELL_BUDGET, Level, MatId, MatchConfig, MatchInit, MatchMode,
    ModuleRef, Needs, Outcome, RejectReason, RestoreError, SIM_VERSION, SandboxOp, SeatId,
    SeatInit, SeatStart, Sim, SimEvent, SpellRef, Spellbook, Stroke, SuddenDeath, Tables, TeamId,
    TickInput, TombstoneMask, TurnPhase, UtilityId, WindPreset, buttons, validate_spellbook,
};

const RIGHT: u16 = 0;
const LEFT: u16 = 32_768;
const UP_RIGHT: u16 = 8_192;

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

fn utility(t: &Tables, id: &str) -> UtilityId {
    let i = t.utilities.iter().position(|u| u.id == id).expect(id);
    UtilityId(u8::try_from(i).expect("< 256"))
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

fn flat_arena(t: &Tables, w: u16, h: u16, spawns: Vec<(u16, u16)>) -> Level {
    let mut lv = Level::flat(w, h);
    let bedrock = mat(t, "Bedrock");
    let stone = mat(t, "Stone");
    // Floor at h - 30..h so feet at h - 31 are well inside respawn bounds (y < h - 20).
    let floor_y = h.saturating_sub(30);
    for y in floor_y..h {
        let m = if y == h - 1 { bedrock } else { stone };
        for x in 0..w {
            lv.cells[usize::from(y) * usize::from(w) + usize::from(x)] = m;
        }
    }
    lv.spawns = spawns;
    lv
}

fn seat_init(_t: &Tables, team: u8, book: Spellbook) -> SeatInit {
    SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book,
        tombstone: TombstoneMask::SOLID,
    }
}

#[test]
fn display_labels_leave_snapshots_and_physics_identical_in_every_mode() {
    let t = tables();
    for mode in [MatchMode::Duel, MatchMode::Live, MatchMode::Sandbox] {
        let mut init = MatchInit::duel(103, &t);
        init.config.mode = mode;
        init.level = flat_arena(&t, 256, 144, vec![(41, 113), (210, 113)]);
        let mut plain = Sim::new(t.clone(), &init).unwrap();
        init.seats[0].spellbook.spell_names[0] = "Star shower".into();
        init.seats[1].spellbook.spell_names[6] = "🌧".repeat(20);
        let mut named = Sim::new(t.clone(), &init).unwrap();
        for tick in 0..24 {
            assert_eq!(plain.state_hash(), named.state_hash());
            assert!(plain.snapshot() == named.snapshot(), "{mode:?} tick {tick}");
            let input = TickInput {
                act: (tick == 6).then_some(Act::Cast { slot: 0, power: 70 }),
                ..Default::default()
            };
            for world in [&mut plain, &mut named] {
                if mode == MatchMode::Live {
                    world.tick_multi(&[input, TickInput::default()], &mut Vec::new());
                } else {
                    world.tick(input, &mut Vec::new());
                }
            }
        }
        if mode == MatchMode::Sandbox {
            let book = init.seats[0].spellbook.clone();
            let mut original = book.clone();
            original.spell_names = Default::default();
            for (s, b) in [(&mut named, book), (&mut plain, original)] {
                s.add_seat(SeatId(2), seat_start(2, b), None, &mut Vec::new())
                    .unwrap();
            }
            assert!(named.snapshot() == plain.snapshot());
            assert_eq!(named.state_hash(), plain.state_hash());
        }
    }
}

fn seat_start(team: u8, book: Spellbook) -> SeatStart {
    SeatStart {
        team: TeamId(team),
        artificers: 1,
        spellbook: book,
        tombstone: TombstoneMask::SOLID,
        skin: None,
    }
}

/// Exercise every Live timer, deliberately crossing the old storage boundary both ways.
/// Live waits of `cd_test_book`'s slots for prices 1 / 5 / 8 / 9 / 13 / 1 / 17.
const LIVE_CD_TICKS: [u16; 7] = [72, 150, 600, 750, 1_350, 72, 1_830];

fn cd_test_book(t: &Tables, swift_id: &str) -> Spellbook {
    let bolt = ("spark_bolt", None);
    let lens = ("rail_lens", None);
    let charge = ("cataclysm_charge", None);
    let light = spell(t, &[bolt]);
    let book = Spellbook {
        name: "LiveCD".into(),
        spell_names: Default::default(),
        spells: [
            light.clone(),
            spell(t, &[lens, lens, bolt]),
            spell(t, &[("bouncy", None), lens, lens, lens, bolt]),
            spell(t, &[lens, lens, lens, lens, bolt]),
            spell(t, &[charge, charge, charge, bolt]),
        ],
        ultimates: [light, spell(t, &[charge, charge, charge, charge, bolt])],
        swift: utility(t, swift_id),
    };
    let costs = validate_spellbook(t, &book).unwrap();
    assert_eq!(costs.map(|c| c.pts), [1, 5, 8, 9, 13, 1, 17]);
    // The shared curve (operator, 2026-12-20) on each spell's full price.
    let rails: Vec<_> = book.spells.iter().chain(&book.ultimates).collect();
    let ticks: Vec<u16> = rails
        .iter()
        .map(|s| sim::live_spell_cd_ticks(t, &s.0))
        .collect();
    assert_eq!(ticks, LIVE_CD_TICKS);
    for (s, ticks) in rails.iter().zip(LIVE_CD_TICKS) {
        assert_eq!(
            sim::cooldown_ticks_for(sim::spell_points(t, &s.0), 0),
            ticks
        );
    }
    book
}

fn shipped_books(t: &Tables) -> Vec<Spellbook> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    content::spellbooks(&set, t).expect("spellbooks load")
}

// ========================================================================= Live-1 tests

#[test]
fn free_order_mixed_fork_matches_in_duel_and_live() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    book.spells[0] = spell(
        &t,
        &[
            ("twin_fork", None),
            ("spark_bolt", None),
            ("canister", None),
        ],
    );
    let cast = TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..TickInput::default()
    };
    for mode in [MatchMode::Duel, MatchMode::Live] {
        let init = MatchInit {
            seed: 7,
            config: MatchConfig {
                mode,
                wind: WindPreset::Calm,
                ..MatchConfig::duel()
            },
            level: flat_arena(&t, 512, 288, vec![(120, 250), (380, 250)]),
            seats: vec![
                seat_init(&t, 0, book.clone()),
                seat_init(&t, 1, book.clone()),
            ],
        };
        let mut game = Sim::new(t.clone(), &init).unwrap();
        let mut out = Vec::new();
        if mode == MatchMode::Live {
            game.tick_multi(&[cast, TickInput::default()], &mut out);
        } else {
            for _ in 0..180 {
                if game.turn().phase == TurnPhase::Action {
                    break;
                }
                game.tick(TickInput::default(), &mut out);
            }
            game.tick(cast, &mut out);
        }
        let kinds: Vec<_> = game.bodies().iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            ["spark_bolt", "canister"].map(|id| sim::BodyKind::Projectile {
                module: module(&t, id),
            }),
            "{mode:?}"
        );
        assert_eq!(
            out.iter()
                .filter(|e| matches!(e, SimEvent::Cast { .. }))
                .count(),
            1
        );
    }
}

#[test]
fn live1_needs_all_and_rotating_seat_order() {
    let t = tables();
    let lv = flat_arena(&t, 512, 288, vec![(120, 250), (380, 250)]);
    let init = MatchInit {
        seed: 7,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t, &init).expect("live sim");
    assert_eq!(sim.needs(), Needs::All);
    assert_eq!(sim.turn().phase, TurnPhase::Sandbox);
    assert!(sim.is_live());
    assert!(!sim.is_open_sandbox());

    // Tick 0: rot = 0 -> seat 0 casts before seat 1.
    let cast = TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast { slot: 0, power: 50 }),
        ..TickInput::default()
    };
    let mut ev = Vec::new();
    sim.tick_multi(&[cast, cast], &mut ev);
    let casters_t0: Vec<ArtificerId> = ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Cast { artificer, .. } => Some(artificer),
            _ => None,
        })
        .collect();
    assert_eq!(casters_t0, vec![ArtificerId(0), ArtificerId(1)]);

    // Advance past 72-tick slot-0 cooldown into tick 75 (rot = (75 / 60) % 2 = 1 -> seat 1 first!).
    for _ in 1..75 {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    ev.clear();
    sim.tick_multi(&[cast, cast], &mut ev);
    let casters_t75: Vec<ArtificerId> = ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Cast { artificer, .. } => Some(artificer),
            _ => None,
        })
        .collect();
    assert_eq!(casters_t75, vec![ArtificerId(1), ArtificerId(0)]);
}

#[test]
fn live1_cooldowns_global_recovery_and_openings() {
    let t = tables();
    // Pick a CD-1 utility and a CD-2 utility from shipped tables.
    let u1_id = t
        .utilities
        .iter()
        .find(|u| u.cooldown_turns == 1)
        .expect("cd1 utility")
        .id
        .clone();
    let u2_id = t
        .utilities
        .iter()
        .find(|u| u.cooldown_turns >= 2)
        .expect("cd2 utility")
        .id
        .clone();
    let book0 = cd_test_book(&t, &u1_id);
    let book1 = cd_test_book(&t, &u2_id);
    let lv = flat_arena(&t, 512, 288, vec![(100, 250), (400, 250)]);
    let init = MatchInit {
        seed: 11,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![seat_init(&t, 0, book0), seat_init(&t, 1, book1)],
    };
    let mut sim = Sim::new(t, &init).expect("live sim");

    // Check opening cooldowns at tick 0.
    let (cds0, sw0, rec0) = sim.live_cooldowns(ArtificerId(0)).expect("live cds");
    assert_eq!(cds0, [0, 0, 0, 900, 900, 0, 900]);
    assert_eq!(sw0, 0);
    assert_eq!(rec0, 0);

    let mut ev = Vec::new();
    // Cast slot 0 (turn-CD 0 -> 72t, global recovery 36t). Note timers tick down at end of tick 0.
    sim.tick_multi(
        &[
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 0, power: 50 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    let (cds0, _, rec0) = sim.live_cooldowns(ArtificerId(0)).unwrap();
    assert_eq!(cds0[0], 71, "72 minus 1 tick");
    assert_eq!(rec0, 35, "36 minus 1 tick");

    // Casting slot 1 on tick 1 is rejected due to global recovery.
    ev.clear();
    sim.tick_multi(
        &[
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 1, power: 50 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            seat: SeatId(0),
            reason: RejectReason::CannotCast
        }
    )));

    // Wait 34 more ticks -> rec0 reaches 0 at tick 36; cast slot 1 (5 points -> 150t).
    for _ in 0..34 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    ev.clear();
    sim.tick_multi(
        &[
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 1, power: 50 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    let (cds0, _, _) = sim.live_cooldowns(ArtificerId(0)).unwrap();
    assert_eq!(cds0[1], LIVE_CD_TICKS[1] - 1, "5 points = 150 ticks");

    // Wait 36 ticks -> cast slot 2 (8 points -> 600t).
    for _ in 0..35 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    sim.tick_multi(
        &[
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 2, power: 50 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    let (cds0, _, _) = sim.live_cooldowns(ArtificerId(0)).unwrap();
    assert_eq!(cds0[2], LIVE_CD_TICKS[2] - 1, "8 points = 600 ticks");

    // Swift CD1 (300t) on seat 0, Swift CD2 (480t) on seat 1.
    sim.tick_multi(
        &[
            TickInput {
                aim: RIGHT,
                act: Some(Act::Swift { power: 50 }),
                ..TickInput::default()
            },
            TickInput {
                aim: LEFT,
                act: Some(Act::Swift { power: 50 }),
                ..TickInput::default()
            },
        ],
        &mut ev,
    );
    assert_eq!(sim.live_cooldowns(ArtificerId(0)).unwrap().1, 299);
    assert_eq!(sim.live_cooldowns(ArtificerId(1)).unwrap().1, 479);
    for (actor, turns) in [(0, 1), (1, 2)] {
        let remaining = sim.live_cooldowns(ArtificerId(actor)).unwrap().1;
        assert_eq!(sim::live_swift_cd_ticks(turns), remaining + 1);
    }

    // Light in slot 5 fires while a weight-nine shot in slot 3 is still warming up.
    while sim.tick_count() < 360 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    let cast = |slot| TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast { slot, power: 50 }),
        ..TickInput::default()
    };
    ev.clear();
    sim.tick_multi(&[cast(5), cast(3)], &mut ev);
    assert_eq!(sim.live_cooldowns(ArtificerId(0)).unwrap().0[5], 71);
    assert_eq!(sim.live_cooldowns(ArtificerId(1)).unwrap().0[3], 539);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            seat: SeatId(1),
            reason: RejectReason::OnCooldown { turns: 9 }
        }
    )));

    while sim.tick_count() < 900 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    sim.tick_multi(&[cast(3), cast(6)], &mut ev);
    assert_eq!(
        sim.live_cooldowns(ArtificerId(0)).unwrap().0[3],
        LIVE_CD_TICKS[3] - 1
    );
    assert_eq!(
        sim.live_cooldowns(ArtificerId(1)).unwrap().0[6],
        LIVE_CD_TICKS[6] - 1
    );
    while sim.tick_count() < 936 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    sim.tick_multi(&[cast(4), TickInput::default()], &mut ev);
    assert_eq!(
        sim.live_cooldowns(ArtificerId(0)).unwrap().0[4],
        LIVE_CD_TICKS[4] - 1
    );
}

#[test]
fn live_cooldown_preview_matches_the_first_cast_with_and_without_purchases() {
    let t = tables();
    for recipe in [
        "ball",
        "ball cooldown_up",
        "ball straight trail",
        "ball straight trail cooldown_up",
        "ball explosive size_up cooldown_up",
        "ball explosive size_up cooldown_up cooldown_up",
        "ball explosive black_hole size_up power_up force_up cooldown_up",
        "ball on_impact gas element:Acid cooldown_up",
    ] {
        let spell = content::starter::recipe(&t, 0, recipe).unwrap();
        let expected = sim::live_spell_cd_ticks(&t, &spell.0);
        let mut init = MatchInit::duel(42, &t);
        init.config.mode = MatchMode::Live;
        let book = &mut init.seats[0].spellbook;
        book.spells.fill(SpellRef(Vec::new()));
        book.ultimates.fill(SpellRef(Vec::new()));
        book.spells[0] = spell;
        let mut game = Sim::new(t.clone(), &init).unwrap();
        let mut events = Vec::new();
        game.tick_multi(
            &[
                TickInput {
                    aim: UP_RIGHT,
                    act: Some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..Default::default()
                },
                TickInput::default(),
            ],
            &mut events,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::Cast { slot: 0, .. })),
            "{recipe}"
        );
        let remaining = game.live_cooldowns(ArtificerId(0)).unwrap().0[0];
        assert_eq!(expected, remaining + 1, "{recipe}");
    }
}

#[test]
fn workshop_spells_open_ready_on_every_key_and_recover_after_casting() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    let big = content::starter::recipe(&t, 0, "ball explosive size_up power_up force_up").unwrap();
    book.spells.fill(big.clone());
    book.ultimates.fill(big);
    assert_eq!(
        validate_spellbook(&t, &book).unwrap().map(|c| c.pts),
        [11; 7]
    );
    let mut init = MatchInit::duel(42, &t);
    init.seats[0].spellbook = book;
    let duel = Sim::new(t.clone(), &init).unwrap();
    assert_eq!(duel.artificers()[0].cooldowns, [0; 7]);
    init.config.mode = MatchMode::Live;
    for slot in 0..7 {
        assert!(!duel.ultimate_at(SeatId(0), slot));
        let mut live = Sim::new(t.clone(), &init).unwrap();
        let timers = |s: &Sim| s.live_cooldowns(ArtificerId(0)).unwrap().0;
        assert_eq!(timers(&live), [0; 7]);
        let mut events = vec![];
        live.tick_multi(
            &[
                TickInput {
                    aim: UP_RIGHT,
                    act: Some(Act::Cast { slot, power: 100 }),
                    ..Default::default()
                },
                TickInput::default(),
            ],
            &mut events,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::Cast { slot: i, .. } if *i == slot))
        );
        let mut expected = [0; 7];
        expected[usize::from(slot)] = 1_049; // 11 points, 17.5s, first tick elapsed.
        assert_eq!(timers(&live), expected);
    }
}

#[test]
fn heavy_books_open_the_leftmost_lightest_spell_in_duel_and_live() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    // Archived opening locks use legacy weights. After the opener fires,
    // the four actual points of Meteor Orb set its recovery.
    book.spells.fill(spell(
        &t,
        &[
            ("cataclysm_charge", None),
            ("cataclysm_charge", None),
            ("bouncy", None),
            ("spark_bolt", None),
        ],
    ));
    book.ultimates.fill(spell(&t, &[("meteor_orb", None)]));
    let costs = validate_spellbook(&t, &book).unwrap();
    assert_eq!(costs.map(|c| c.pts), [10, 10, 10, 10, 10, 9, 9]);
    let mut init = MatchInit::duel(42, &t);
    init.seats[0].spellbook = book;
    let duel = Sim::new(t.clone(), &init).unwrap();
    assert_eq!(duel.artificers()[0].cooldowns, [1, 1, 1, 1, 1, 0, 1]);
    init.config.mode = MatchMode::Live;
    let mut live = Sim::new(t, &init).unwrap();
    let cds = live.live_cooldowns(ArtificerId(0)).unwrap().0;
    assert_eq!(cds, [900, 900, 900, 900, 900, 0, 900]);
    let mut ev = Vec::new();
    live.tick_multi(
        &[
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 5, power: 50 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 5, .. }))
    );
    assert_eq!(
        live.live_cooldowns(ArtificerId(0)).unwrap().0,
        [899, 899, 899, 899, 899, 71, 899]
    );
}

#[test]
fn live1_hover_recharge_grounded_and_airborne() {
    let t = tables();
    let lv = flat_arena(&t, 512, 288, vec![(120, 257), (380, 257)]);
    let init = MatchInit {
        seed: 3,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t, &init).expect("live sim");
    let mut ev = Vec::new();
    let hover = TickInput {
        buttons: buttons::HOVER,
        ..TickInput::default()
    };
    // Drain hover completely (15 ticks of jump, then 120).
    for _ in 0..140 {
        sim.tick_multi(&[hover, TickInput::default()], &mut ev);
    }
    assert_eq!(sim.artificers()[0].hover, 0);

    // Wait until grounded with hover still 0 by tapping hover on landing, then release.
    while !sim.artificers()[0].grounded {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    // Drain once briefly to reset hover_off_ticks while grounded.
    sim.tick_multi(&[hover, TickInput::default()], &mut ev);
    // Let settle back on ground if lifted slightly, then hold still.
    // Start high up in the air on a tall 512×576 arena so the artificer stays airborne through
    // the full 24-tick delay + 60-tick recharge window!
    let lv_air = flat_arena(&tables(), 512, 576, vec![(120, 30), (380, 540)]);
    let mut air_init = init.clone();
    air_init.level = lv_air;
    air_init.config.gravity = sim::GravityPreset::Low;
    let mut sim_air = Sim::new(tables(), &air_init).expect("air sim");
    // Hover 60 ticks near ceiling to drain ~50% hover while staying high up.
    for _ in 0..60 {
        sim_air.tick_multi(&[hover, TickInput::default()], &mut ev);
    }
    let after_drain = sim_air.artificers()[0].hover;
    assert!(after_drain < 60, "hover drained: {after_drain}");
    // First 24 ticks off hover: NO recharge!
    for _ in 0..24 {
        sim_air.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    assert_eq!(
        sim_air.artificers()[0].hover,
        after_drain,
        "no recharge during 24-tick delay"
    );
    // Next 60 ticks while still airborne: +20 units (20/s exact).
    let mut airborne_ticks = 0;
    for _ in 0..60 {
        if !sim_air.artificers()[0].grounded {
            airborne_ticks += 1;
        }
        sim_air.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    let after_air = sim_air.artificers()[0].hover;
    assert_eq!(
        airborne_ticks, 60,
        "stayed airborne all 60 ticks: {airborne_ticks}"
    );
    assert!(
        (after_air as i32 - (after_drain as i32 + 20)).abs() <= 1,
        "airborne recharge 20/s: {after_drain} -> {after_air}"
    );

    // Now wait until grounded, wait 60 ticks while grounded -> +65/s (caps at 100).
    // Drain hover from grounded in a low-ceiling corridor so seat 0 stays grounded!
    let mut lv_low = flat_arena(&tables(), 512, 288, vec![(120, 257), (380, 257)]);
    let stone = mat(&tables(), "Stone");
    for x in 100usize..140 {
        lv_low.cells[242 * 512 + x] = stone;
    }
    let mut sim_g = Sim::new(
        tables(),
        &MatchInit {
            level: lv_low,
            ..init
        },
    )
    .expect("grounded sim");
    for _ in 0..100 {
        sim_g.tick_multi(&[hover, TickInput::default()], &mut ev);
    }
    let g0 = sim_g.artificers()[0].hover;
    assert!(g0 < 25);
    for _ in 0..24 {
        sim_g.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    assert_eq!(sim_g.artificers()[0].hover, g0, "24t delay grounded");
    for _ in 0..60 {
        sim_g.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    let g1 = sim_g.artificers()[0].hover;
    assert!(
        (g1 as i32 - (g0 as i32 + 65)).abs() <= 2,
        "grounded recharge ~65/s: {g0} -> {g1}"
    );
}

#[test]
fn live1_status_dot_and_contact_cap_every_120_ticks() {
    let t = tables();
    let mut lv = flat_arena(&t, 512, 288, vec![(120, 257), (380, 257)]);
    // Put a Burning Wood / Fire bed under seat 0 so it takes contact damage (capped 20/120t) + Burning DoT.
    let wood = mat(&t, "Wood");
    let fire = mat(&t, "Fire");
    for x in 110usize..130 {
        lv.cells[258 * 512 + x] = wood;
        lv.cells[257 * 512 + x] = fire;
    }
    let init = MatchInit {
        seed: 5,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t, &init).expect("live sim");
    let mut contact_w1 = 0u16;
    let mut status_at_120 = false;
    let mut ev = Vec::new();
    for tick in 0..120 {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        for e in &ev {
            if let SimEvent::Damage {
                artificer: ArtificerId(0),
                amount,
                cause,
                ..
            } = *e
            {
                match cause {
                    sim::DamageCause::Contact { .. } => contact_w1 += amount,
                    sim::DamageCause::Status { .. } => {
                        assert_eq!(tick, 119, "status DoT fires on 120th tick (index 119)");
                        status_at_120 = true;
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(
        contact_w1 <= 20,
        "contact cap <= 20 in first 120-tick window, got {contact_w1}"
    );
    assert!(status_at_120, "status DoT fired at tick 120");
}

#[test]
fn live1_sudden_death_sml_timing_and_tide() {
    let t = tables();
    for &(w, h, start_t, rise_px) in &[
        (512u16, 288u16, 5400u32, 8u16),
        (768u16, 432u16, 7200u32, 12u16),
        (1024u16, 576u16, 9000u32, 16u16),
    ] {
        // Put spawns near top on solid ledges so players survive past sudden death.
        let mut lv = Level::flat(w, h);
        let bedrock = mat(&t, "Bedrock");
        for x in 0..w {
            lv.cells[usize::from(h - 1) * usize::from(w) + usize::from(x)] = bedrock;
        }
        for sx in [60u16, w - 60] {
            for x in sx - 10..=sx + 10 {
                lv.cells[usize::from(60u16) * usize::from(w) + usize::from(x)] = bedrock;
            }
        }
        lv.spawns = vec![(60, 59), (w - 60, 59)];
        let init = MatchInit {
            seed: 9,
            config: MatchConfig {
                mode: MatchMode::Live,
                hp: 500,
                wind: WindPreset::Calm,
                sudden_death: SuddenDeath {
                    calamity: Some(Calamity::LavaTide),
                    start_round: 8,
                },
                ..MatchConfig::duel()
            },
            level: lv,
            seats: vec![
                seat_init(&t, 0, t.default_spellbook.clone()),
                seat_init(&t, 1, t.default_spellbook.clone()),
            ],
        };
        let mut sim = Sim::new(t.clone(), &init).expect("sd sim");
        let lava = mat(&t, "Lava");
        let lava_count = |s: &Sim| s.cells().iter().filter(|c| c.mat == lava).count();
        let mut ev = Vec::new();
        let mut warned_at = None;
        let mut first_rise_at = None;
        let mut second_rise_at = None;
        let mut prev_lava = 0usize;

        for tick in 0..=(start_t + 220) {
            ev.clear();
            sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
            if ev
                .iter()
                .any(|e| matches!(e, SimEvent::SuddenDeath { round: 1 }))
            {
                warned_at = Some(tick);
            }
            let lc = lava_count(&sim);
            if lc > prev_lava {
                if first_rise_at.is_none() {
                    first_rise_at = Some(tick);
                    // Verify rise_px rows of lava were filled (minus bedrock row h - 1).
                    assert!(lc >= usize::from(w) * usize::from(rise_px.saturating_sub(1)));
                } else if second_rise_at.is_none() && tick > start_t + 60 {
                    second_rise_at = Some(tick);
                }
            }
            prev_lava = lc;
        }
        assert_eq!(warned_at, Some(start_t), "{w}x{h} warning tick");
        assert_eq!(
            first_rise_at,
            Some(start_t + 30),
            "{w}x{h} 30-tick warning before first rise"
        );
        assert_eq!(
            second_rise_at,
            Some(start_t + 210),
            "{w}x{h} +180 ticks cadence"
        );
    }
}

#[test]
fn live1_immediate_death_and_win_check() {
    let t = tables();
    // Open bottom abyss under seat 1 so seat 1 rings out immediately.
    let mut lv = Level::flat(512, 288);
    let bedrock = mat(&t, "Bedrock");
    for x in 0..200 {
        lv.cells[287 * 512 + x] = bedrock;
    }
    for x in 200..512 {
        lv.cells[287 * 512 + x] = MatId::AIR;
    }
    lv.spawns = vec![(100, 286), (400, 280)];
    let init = MatchInit {
        seed: 2,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 100,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t, &init).expect("live sim");
    let victim = sim
        .artificers()
        .iter()
        .find(|w| w.seat == Some(SeatId(1)))
        .unwrap()
        .id;
    let mut ev = Vec::new();
    let mut out_tick = None;
    for tick in 0..60 {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        if ev
            .iter()
            .any(|e| matches!(e, SimEvent::RingOut { artificer, .. } if *artificer == victim))
        {
            out_tick = Some(tick);
            break;
        }
    }
    assert!(
        out_tick.is_some_and(|tk| tk < 30),
        "immediate ring-out: {out_tick:?}"
    );
    // Lives (`lives-spec.md` §2): the ring-out costs one of four lives, the match goes on, and the
    // Artificer is placed back on solid ground by the fallback when its pick window closes unpicked.
    let life = sim.live_life(victim).expect("live trial lives");
    assert_eq!(
        (life.lives, life.down),
        (sim::LIVE_TRIAL_LIVES - 1, sim::DOWN_TOTAL_TICKS)
    );
    assert_eq!(sim.needs(), Needs::All);
    let mut placed = false;
    for _ in 0..sim::DOWN_TOTAL_TICKS {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        placed |= ev
            .iter()
            .any(|e| matches!(e, SimEvent::Respawned { artificer, .. } if *artificer == victim));
    }
    assert!(placed, "placed back after {} ticks", sim::DOWN_TOTAL_TICKS);
    let w = *sim.artificers().iter().find(|w| w.id == victim).unwrap();
    assert!(
        w.alive && w.hp == w.max_hp && w.pos.x < 200,
        "on the floor side: {w:?}"
    );
    assert_eq!(
        sim.live_life(victim).unwrap().shield,
        sim::SPAWN_SHIELD_TICKS
    );
    assert!(
        !matches!(sim.needs(), Needs::Finished(Outcome::Win(TeamId(0)))),
        "one ring-out no longer ends a four-life match"
    );
}

#[test]
fn live1_cell_budget_rotation_and_inv4() {
    let t = tables();
    let mut lv = flat_arena(&t, 512, 288, vec![(60, 257), (450, 257)]);
    let sand = mat(&t, "Sand");
    let water = mat(&t, "Water");
    // Fill upper half of grid with falling Sand and Water so almost all chunks wake at once.
    for y in 20usize..120 {
        for x in 10usize..500 {
            lv.cells[y * 512 + x] = if (x + y) % 2 == 0 { sand } else { water };
        }
    }
    let init = MatchInit {
        seed: 42,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("budget sim");
    sim.set_live_cell_budget(4_096); // ~4 full chunks per tick
    let mut ev = Vec::new();
    let mut max_chunks = 0u16;
    for tick in 0..120 {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        max_chunks = max_chunks.max(sim.stats().awake_chunks);
        sim.check_cells()
            .unwrap_or_else(|v| panic!("INV-4 failed at tick {tick}: {v:?}"));
        sim.check_actors()
            .unwrap_or_else(|e| panic!("INV-5/6/8 failed at tick {tick}: {e}"));
    }
    // 4096 cells / 1024 per full chunk -> should stay bounded well below all 144 chunks!
    assert!(
        max_chunks <= 16,
        "budget 4096 bounded awake_chunks per tick: max={max_chunks}"
    );
    // Verify INV-3 snapshot round-trip preserves budget & cursor identically!
    let snap = sim.snapshot();
    let mut back = Sim::restore(t, &snap).expect("restore budgeted live sim");
    assert_eq!(back.state_hash(), sim.state_hash());
    for _ in 0..20 {
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        back.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
    }
    assert_eq!(back.state_hash(), sim.state_hash());
}

#[test]
fn live1_per_seat_projectile_share_body_cap() {
    let t = tables();
    // 6-seat open Sandbox -> per-seat cap = max(16, 600 / 6) = 100.
    let mut book = t.default_spellbook.clone();
    // Put a 5-copy mine / lob spell in slot 0 so bodies stay alive cleanly.
    book.spells[0] = spell(&t, &[("starburst_ring", None), ("rune_mine", None)]);
    validate_spellbook(&t, &book).expect("mine book valid");

    let spawns = vec![
        (60, 257),
        (140, 257),
        (220, 257),
        (300, 257),
        (380, 257),
        (450, 257),
    ];
    let lv = flat_arena(&t, 512, 288, spawns);
    let seats = (0..6).map(|i| seat_init(&t, i, book.clone())).collect();
    let init = MatchInit {
        seed: 77,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            hp: 1000,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats,
    };
    let mut sim = Sim::new(t, &init).expect("6-seat open sandbox");
    assert_eq!(sim.needs(), Needs::All);
    assert_eq!(sim.seat_body_cap(), 100);

    let mut ev = Vec::new();
    // Enable NoCooldowns for seat 0 so it can spam mines until hitting its 100-body share!
    let mut ins = [TickInput::default(); 6];
    ins[0].act = Some(Act::Sandbox(SandboxOp::NoCooldowns(true)));
    sim.tick_multi(&ins, &mut ev);

    let mut saw_body_cap = false;
    for k in 0..30 {
        ev.clear();
        let mut ins = [TickInput::default(); 6];
        ins[0] = TickInput {
            aim: 4_096 + (k as u16) * 512,
            act: Some(Act::Cast { slot: 0, power: 40 }),
            ..TickInput::default()
        };
        sim.tick_multi(&ins, &mut ev);
        assert!(
            sim.seat_live_bodies(0) <= 100,
            "seat 0 never exceeds its 100-body share"
        );
        if ev.iter().any(|e| {
            matches!(
                e,
                SimEvent::InputRejected {
                    seat: SeatId(0),
                    reason: RejectReason::BodyCap
                }
            )
        }) {
            saw_body_cap = true;
            break;
        }
    }
    assert!(
        saw_body_cap,
        "seat 0 hit RejectReason::BodyCap at 100 bodies"
    );

    // Seat 1 is NOT starved and can still cast freely!
    ev.clear();
    let mut ins = [TickInput::default(); 6];
    ins[1] = TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast { slot: 0, power: 40 }),
        ..TickInput::default()
    };
    sim.tick_multi(&ins, &mut ev);
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::Cast {
                artificer: ArtificerId(1),
                ..
            }
        )),
        "seat 1 casts unhindered while seat 0 is capped"
    );
    assert!(sim.seat_live_bodies(1) > 0);
}

// ========================================================================= Lab-1 tests

#[test]
fn lab1_dynamic_seats_add_remove_slot_reuse_and_body_cleanup() {
    let t = tables();
    let lv = flat_arena(&t, 512, 288, vec![]);
    let init = MatchInit {
        seed: 101,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            hp: 200,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![], // Empty open Sandbox!
    };
    let mut sim = Sim::new_open_sandbox(t.clone(), &init).expect("0-seat open sandbox");
    assert_eq!(sim.needs(), Needs::All);
    assert!(sim.is_open_sandbox());
    assert!(sim.artificers().is_empty());

    // Build a book with a Paint spell so we also verify LiveStroke cleanup on remove_seat!
    let mut paint_book = t.default_spellbook.clone();
    let pm = t
        .modules
        .iter()
        .enumerate()
        .find(|(_, m)| {
            matches!(
                m.kind,
                sim::tables::ModuleKind::Delivery(sim::tables::DeliveryKind::Paint)
            ) && !m.ultimate_only
        })
        .expect("paint module");
    paint_book.spells[0] = SpellRef(vec![ModuleRef {
        module: pm.0 as u8,
        material: pm.1.materials.first().copied(),
    }]);
    validate_spellbook(&t, &paint_book).expect("paint book valid");

    let mut ev = Vec::new();
    // Add seats 0..6 with a mix of exact, snapped, invalid (in solid floor -> fallback), and None `at`.
    let a0 = sim
        .add_seat(
            SeatId(0),
            seat_start(0, paint_book.clone()),
            Some((100, 250)),
            &mut ev,
        )
        .expect("add seat 0");
    let a1 = sim
        .add_seat(
            SeatId(1),
            seat_start(1, t.default_spellbook.clone()),
            Some((200, 280)),
            &mut ev,
        )
        .expect("add seat 1 (deep in floor -> fallback)");
    let a2 = sim
        .add_seat(SeatId(2), seat_start(2, paint_book.clone()), None, &mut ev)
        .expect("add seat 2 (None -> fallback)");
    assert_eq!(a0, ArtificerId(0));
    assert_eq!(a1, ArtificerId(1));
    assert_eq!(a2, ArtificerId(2));
    // Duplicate seat rejected.
    assert_eq!(
        sim.add_seat(
            SeatId(2),
            seat_start(2, t.default_spellbook.clone()),
            None,
            &mut ev
        ),
        Err(RejectReason::BadTarget)
    );
    // Out-of-range seat rejected.
    assert_eq!(
        sim.add_seat(
            SeatId(6),
            seat_start(6, t.default_spellbook.clone()),
            None,
            &mut ev
        ),
        Err(RejectReason::BadTarget)
    );

    // Seat 2 casts a Paint stroke + seat 0 casts a bolt.
    let s2_pos = sim
        .artificers()
        .into_iter()
        .find(|a| a.id == a2)
        .unwrap()
        .pos;
    let stroke = Stroke::from_slice(&[
        (
            (s2_pos.x + 15).clamp(10, 500) as u16,
            s2_pos.y.clamp(20, 240) as u16,
        ),
        (
            (s2_pos.x + 90).clamp(10, 500) as u16,
            s2_pos.y.clamp(20, 240) as u16,
        ),
    ])
    .unwrap();
    let mut ins = [TickInput::default(); 6];
    ins[2] = TickInput {
        aim: RIGHT,
        act: Some(Act::CastStroke { slot: 0, stroke }),
        ..TickInput::default()
    };
    ins[0] = TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast { slot: 1, power: 60 }),
        ..TickInput::default()
    };
    sim.tick_multi(&ins, &mut ev);
    assert!(
        sim.seat_live_bodies(2) > 0,
        "seat 2 spawned pen body + stroke"
    );

    // Remove seat 2 mid-stroke -> artificer, bodies, AND strokes removed immediately!
    sim.remove_seat(SeatId(2));
    assert!(sim.artificers().iter().all(|a| a.seat != Some(SeatId(2))));
    assert_eq!(sim.seat_live_bodies(2), 0);

    // Snapshot & restore right after removal (verifies zero orphan strokes!).
    let snap = sim.snapshot();
    let mut restored = Sim::restore(t.clone(), &snap).expect("restore after seat removal");
    assert_eq!(restored.state_hash(), sim.state_hash());

    // Immediately reuse slot 2 with a new seat!
    let a2_new = sim
        .add_seat(
            SeatId(2),
            seat_start(2, t.default_spellbook.clone()),
            Some((320, 245)),
            &mut ev,
        )
        .expect("reuse slot 2");
    assert_eq!(a2_new, ArtificerId(2), "reused smallest free artificer id");
    sim.check_cells().expect("INV-4");
    sim.check_actors().expect("INV-5/6/8");

    // Step 30 ticks and verify restored + same add_seat matches bit-for-bit!
    let _ = restored
        .add_seat(
            SeatId(2),
            seat_start(2, t.default_spellbook.clone()),
            Some((320, 245)),
            &mut Vec::new(),
        )
        .expect("reuse slot 2 on restored");
    for _ in 0..30 {
        sim.tick_multi(&[TickInput::default(); 6], &mut ev);
        restored.tick_multi(&[TickInput::default(); 6], &mut Vec::new());
    }
    assert_eq!(sim.state_hash(), restored.state_hash());
}

#[test]
fn lab1_stroke_timers_and_respawn_follow_weight_across_storage_arrays() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    book.spells[0] = spell(&t, &[("world_brush", Some("Metal"))]);
    // Same recovery as the archived spell, with no tier-specific respawn lock.
    book.spells[1] = content::starter::recipe(&t, 1, "brush:Ice size_up size_up size_up").unwrap();
    book.ultimates[1] = spell(&t, &[("runic_painter", Some("Stone"))]);
    let mut init = MatchInit::duel(19, &t);
    init.config.mode = MatchMode::Sandbox;
    init.seats[1].spellbook = book.clone();
    init.level = flat_arena(&t, 512, 288, vec![(100, 250), (420, 250)]);
    for row in init.level.cells.chunks_mut(512).skip(258) {
        row[380..460].fill(MatId::AIR);
    }

    // Paint away from the hole so the caster falls through it before either timer expires.
    // Each wait is the shared price curve on that slot's recipe.
    let slots = [
        (0, &book.spells[0]),
        (1, &book.spells[1]),
        (6, &book.ultimates[1]),
    ];
    let slots = slots.map(|(slot, spell)| (slot, sim::live_spell_cd_ticks(&t, &spell.0)));
    for (slot, ticks) in slots {
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut ev = Vec::new();
        let cast = TickInput {
            act: Some(Act::CastStroke {
                slot,
                stroke: Stroke::from_slice(&[(330, 180), (350, 190)]).unwrap(),
            }),
            ..TickInput::default()
        };
        let actor = ArtificerId(1);
        sim.tick_multi(&[TickInput::default(), cast], &mut ev);
        let timer = |sim: &Sim| sim.live_cooldowns(actor).unwrap().0[usize::from(slot)];
        assert_eq!(timer(&sim), ticks - 1);
        let respawned = (1..71).any(|_| {
            ev.clear();
            sim.tick_multi(&[TickInput::default(); 2], &mut ev);
            ev.iter()
                .any(|e| matches!(e, SimEvent::Respawned { artificer, .. } if *artificer == actor))
        });
        assert!(respawned, "expected early respawn in slot {slot}");
        let remaining = if slot == 0 {
            ticks - sim.tick_count() as u16
        } else {
            0
        };
        assert_eq!(timer(&sim), remaining);
        assert_eq!(
            sim.artificers()[1].cooldowns[usize::from(slot)],
            remaining.div_ceil(300).min(u16::from(sim::MAX_COOLDOWN)) as u8
        );
    }
}

#[test]
fn lab1_open_sandbox_instant_respawn_and_per_seat_ops() {
    let t = tables();
    // Hole in the floor on the right so seat 1 falls into the abyss and rings out!
    let mut lv = flat_arena(&t, 512, 288, vec![(100, 250), (420, 250)]);
    for y in 258usize..288 {
        for x in 380usize..460 {
            lv.cells[y * 512 + x] = MatId::AIR;
        }
    }
    let init = MatchInit {
        seed: 19,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            hp: 100,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("2-seat open sandbox");
    assert!(sim.is_open_sandbox());

    let mut ev = Vec::new();
    // 1. SandboxOp::Control is refused in open sessions!
    sim.tick_multi(
        &[
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::Control {
                    artificer: ArtificerId(1),
                })),
                ..TickInput::default()
            },
            TickInput::default(),
        ],
        &mut ev,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            seat: SeatId(0),
            reason: RejectReason::BadTarget
        }
    )));

    // 2. Per-seat NoCooldowns: seat 0 enables it; seat 1 does NOT have it!
    ev.clear();
    sim.tick_multi(
        &[
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
                ..TickInput::default()
            },
            TickInput {
                aim: UP_RIGHT,
                act: Some(Act::Cast { slot: 0, power: 50 }),
                ..TickInput::default()
            },
        ],
        &mut ev,
    );
    // Next tick: both cast slot 0 again -> seat 0 succeeds, seat 1 rejected!
    ev.clear();
    let cast0 = TickInput {
        aim: UP_RIGHT,
        act: Some(Act::Cast { slot: 0, power: 50 }),
        ..TickInput::default()
    };
    sim.tick_multi(&[cast0, cast0], &mut ev);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Cast {
            artificer: ArtificerId(0),
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            seat: SeatId(1),
            ..
        }
    )));

    // 3. Per-seat Paint and SpawnDummy work.
    ev.clear();
    let sand = mat(&t, "Sand");
    sim.tick_multi(
        &[
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::Paint {
                    x: 150,
                    y: 200,
                    mat: sand,
                    radius: 4,
                })),
                ..TickInput::default()
            },
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 250, y: 240 })),
                ..TickInput::default()
            },
        ],
        &mut ev,
    );
    assert_eq!(sim.artificers().len(), 3, "dummy spawned");
    assert_eq!(sim.cells()[200 * 512 + 150].mat, sand);

    // 4. Seat 1 falls through the hole -> rings out and IMMEDIATELY respawns with full HP!
    let mut saw_ringout = false;
    let mut saw_respawn = false;
    for _ in 0..80 {
        ev.clear();
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        if ev.iter().any(|e| {
            matches!(
                e,
                SimEvent::RingOut {
                    artificer: ArtificerId(1),
                    ..
                }
            )
        }) {
            saw_ringout = true;
        }
        if ev.iter().any(|e| {
            matches!(
                e,
                SimEvent::Respawned {
                    artificer: ArtificerId(1),
                    ..
                }
            )
        }) {
            saw_respawn = true;
            let a1 = sim
                .artificers()
                .into_iter()
                .find(|a| a.id == ArtificerId(1))
                .unwrap();
            assert!(a1.alive && a1.hp == a1.max_hp);
            assert_eq!(a1.stains, [0; sim::STATUS_KINDS]);
            break;
        }
    }
    assert!(
        saw_ringout && saw_respawn,
        "ringout={saw_ringout} respawn={saw_respawn}"
    );
    assert_eq!(sim.needs(), Needs::All, "open sandbox never ends");
}

#[test]
fn lab1_respawn_validator_snap_gap_relaxation_and_all_lava_fallback() {
    let t = tables();
    // 1. Hazard rejection + snap within 16 px.
    let mut lv = flat_arena(&t, 512, 288, vec![(100, 250), (400, 250)]);
    let lava = mat(&t, "Lava");
    let acid = mat(&t, "Acid");
    for y in 230usize..258 {
        for x in 200usize..212 {
            lv.cells[y * 512 + x] = lava;
        }
        for x in 260usize..272 {
            lv.cells[y * 512 + x] = acid;
        }
    }
    let init = MatchInit {
        seed: 1,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 100,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
        ],
    };
    let sim = Sim::new(t.clone(), &init).expect("sim");
    assert!(!sim.respawn_ok(ArtificerId(0), 206, 248), "lava rejected");
    assert!(!sim.respawn_ok(ArtificerId(0), 266, 248), "acid rejected");
    assert!(
        !sim.respawn_ok(ArtificerId(0), 400, 250),
        "enemy proximity rejected"
    );
    let snapped = sim.respawn_snap(ArtificerId(0), 206, 248);
    assert!(snapped.is_some(), "snaps outside narrow 12px lava pool");
    let (sx, sy) = snapped.unwrap();
    assert!(sim.respawn_ok(ArtificerId(0), sx, sy));

    // 2. Crowded tiny map forces gap relaxation (40 -> 20 -> 8).
    let mut crowded = Level::flat(96, 80);
    let stone = mat(&t, "Stone");
    for y in 55usize..80 {
        for x in 0usize..96 {
            crowded.cells[y * 96 + x] = stone;
        }
    }
    // Enemies span the whole 96×55 open space so every valid point is < 40 px from an enemy.
    crowded.spawns = vec![(14, 50), (24, 30), (50, 30), (76, 30)];
    let init_crowded = MatchInit {
        seed: 2,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 100,
            ..MatchConfig::duel()
        },
        level: crowded,
        seats: vec![
            seat_init(&t, 0, t.default_spellbook.clone()),
            seat_init(&t, 1, t.default_spellbook.clone()),
            seat_init(&t, 2, t.default_spellbook.clone()),
            seat_init(&t, 3, t.default_spellbook.clone()),
        ],
    };
    let sim_crowded = Sim::new(t.clone(), &init_crowded).expect("crowded sim");
    let mut spots = Vec::new();
    sim_crowded.respawn_spots(ArtificerId(0), &mut spots);
    assert!(
        !spots.is_empty(),
        "gap relaxation finds spots on crowded map"
    );
    assert!(
        spots.iter().all(|s| s.enemy_dist < 40 && s.enemy_dist >= 8),
        "relaxed below 40 px: {spots:?}"
    );

    // 3. All-lava map: fallback NEVER fails!
    let mut all_lava = Level::flat(128, 96);
    for c in &mut all_lava.cells {
        *c = lava;
    }
    all_lava.spawns = vec![(40, 40), (88, 40)];
    let sim_lava = Sim::new(
        t.clone(),
        &MatchInit {
            seed: 3,
            config: MatchConfig {
                mode: MatchMode::Live,
                hp: 100,
                ..MatchConfig::duel()
            },
            level: all_lava,
            seats: vec![
                seat_init(&t, 0, t.default_spellbook.clone()),
                seat_init(&t, 1, t.default_spellbook.clone()),
            ],
        },
    )
    .expect("lava sim");
    let fb = sim_lava.respawn_fallback(ArtificerId(0));
    assert_eq!(fb, (64, 16), "all-lava guaranteed top-centre fallback");
}

#[test]
fn lab1_honest_play_roundtrip_shipped_books_and_b1_b2_b3_b4() {
    let t = tables();
    let books = shipped_books(&t);
    let mut rng = FuzzRng(0xB1B2_B3B4_CAFE_BABEu64);
    let mut ev = Vec::new();

    // B1 + B2 + B3 explicit assertions in Open Sandbox:
    // - Off-grid SpawnDummy (x < 4, x > w - 4, y < 13) rejected cleanly
    // - Live dummies capped at 10 so all 6 player seats always fit
    // - Knocked-out dummies are removed and free their ids (< 16)
    {
        let mut lv = flat_arena(&t, 256, 160, vec![]);
        // Abyss pit on the right so dummies spawned over it ring out and are removed!
        for y in 130usize..160 {
            for x in 190usize..240 {
                lv.cells[y * 256 + x] = MatId::AIR;
            }
        }
        let mut sim = Sim::new_open_sandbox(
            t.clone(),
            &MatchInit {
                seed: 505,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 100,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![],
            },
        )
        .unwrap();
        let _ = sim
            .add_seat(
                SeatId(0),
                seat_start(0, books[0].clone()),
                Some((60, 125)),
                &mut ev,
            )
            .unwrap();

        // B1: edge coordinates rejected with BadTarget.
        for &(bx, by) in &[
            (0, 100),
            (3, 100),
            (253, 100),
            (255, 100),
            (100, 0),
            (100, 12),
        ] {
            ev.clear();
            sim.tick_multi(
                &[TickInput {
                    act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: bx, y: by })),
                    ..TickInput::default()
                }],
                &mut ev,
            );
            assert!(
                ev.iter().any(|e| matches!(
                    e,
                    SimEvent::InputRejected {
                        seat: SeatId(0),
                        reason: RejectReason::BadTarget
                    }
                )),
                "B1: SpawnDummy({bx}, {by}) must be rejected"
            );
        }

        // B3: spawn 10 dummies -> 11th rejected, AND all 5 remaining player seats (1..6) still fit!
        for k in 0..10u16 {
            ev.clear();
            sim.tick_multi(
                &[TickInput {
                    act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                        x: 20 + k * 14,
                        y: 120,
                    })),
                    ..TickInput::default()
                }],
                &mut ev,
            );
            assert!(
                !ev.iter()
                    .any(|e| matches!(e, SimEvent::InputRejected { .. })),
                "dummy {k} accepted"
            );
        }
        // 11th dummy refused.
        ev.clear();
        sim.tick_multi(
            &[TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 100, y: 120 })),
                ..TickInput::default()
            }],
            &mut ev,
        );
        assert!(ev.iter().any(|e| matches!(
            e,
            SimEvent::InputRejected {
                seat: SeatId(0),
                reason: RejectReason::BadTarget
            }
        )));
        // All 5 remaining seats (1..6) still join cleanly!
        for s in 1..6u8 {
            sim.add_seat(
                SeatId(s),
                seat_start(s, books[usize::from(s) % books.len()].clone()),
                None,
                &mut ev,
            )
            .unwrap_or_else(|e| panic!("B3: seat {s} must fit with 10 dummies: {e:?}"));
        }
        assert_eq!(sim.artificers().len(), 16);
        assert!(Sim::restore(t.clone(), &sim.snapshot()).is_ok());

        // B2 + B3: remove seat 5, spawn a dummy over the abyss pit, watch it ring out & get removed!
        sim.remove_seat(SeatId(5));
        sim.remove_seat(SeatId(4));
        // Kill one of the 10 dummies by removing seat 0..3 and spawning a dummy at pit x=215 after freeing a dummy?
        // Actually drop dummy count by spawning over pit on a fresh open sandbox to test removal + id reuse!
        let mut pit_lv = flat_arena(&t, 256, 160, vec![]);
        for y in 130usize..160 {
            for x in 190usize..240 {
                pit_lv.cells[y * 256 + x] = MatId::AIR;
            }
        }
        let mut pit_sim = Sim::new_open_sandbox(
            t.clone(),
            &MatchInit {
                seed: 506,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 100,
                    ..MatchConfig::duel()
                },
                level: pit_lv,
                seats: vec![],
            },
        )
        .unwrap();
        let _ = pit_sim
            .add_seat(
                SeatId(0),
                seat_start(0, books[0].clone()),
                Some((60, 125)),
                &mut ev,
            )
            .unwrap();
        for _ in 0..20 {
            // Repeatedly spawn dummy over abyss pit -> if ids ever reached 16 or dead dummies
            // stayed, restore or spawn would fail!
            pit_sim.tick_multi(
                &[TickInput {
                    act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 215, y: 150 })),
                    ..TickInput::default()
                }],
                &mut ev,
            );
            for _ in 0..20 {
                pit_sim.tick_multi(&[TickInput::default()], &mut ev);
            }
            let snap = pit_sim.snapshot();
            let mut back = Sim::restore(t.clone(), &snap).expect("B2+B3 restore after dummy churn");
            assert_eq!(back.state_hash(), pit_sim.state_hash());
        }
        assert_eq!(
            pit_sim.artificers().len(),
            1,
            "all ringed-out dummies removed cleanly"
        );
    }

    // B4 + full shipped-books honest-play INV-3 roundtrip across Duel, 4-seat FFA, 6-seat Live,
    // and Open Sandbox (including straight-up Low-gravity high-lob Boulder/Flask from high ledge!).
    let mut high_lob_lv = flat_arena(
        &t,
        512,
        288,
        vec![
            (64, 40),
            (144, 40),
            (224, 40),
            (304, 40),
            (384, 40),
            (448, 40),
        ],
    );
    let stone = mat(&t, "Stone");
    for &(sx, sy) in &high_lob_lv.spawns {
        for x in (sx - 8)..=(sx + 8) {
            high_lob_lv.cells[usize::from(sy + 1) * 512 + usize::from(x)] = stone;
        }
    }
    let mut high_lob_init = MatchInit {
        seed: 888,
        config: MatchConfig {
            mode: MatchMode::Live,
            hp: 400,
            gravity: sim::GravityPreset::Low,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: high_lob_lv,
        seats: (0..6)
            .map(|i| seat_init(&t, i, books[usize::from(i) % books.len()].clone()))
            .collect(),
    };
    // Cast every spell straight up (aim = 16384 = 90° up) at 100% power under Low gravity so
    // high lobs climb far above y = -200, restoring every 4 ticks!
    let mut lob_sim = Sim::new(t.clone(), &high_lob_init).unwrap();
    let mut min_body_y = 0i32;
    for tk in 0..160u32 {
        let mut ins = [TickInput::default(); 6];
        for (s, inp) in ins.iter_mut().enumerate() {
            inp.aim = 16_384; // straight up!
            if tk % 40 == s as u32 * 5 {
                inp.act = Some(Act::Cast {
                    slot: ((tk / 40 + s as u32) % 5) as u8,
                    power: 100,
                });
            }
        }
        lob_sim.tick_multi(&ins, &mut ev);
        ev.clear();
        for b in lob_sim.bodies() {
            min_body_y = min_body_y.min(b.pos.y);
        }
        if tk % 4 == 3 {
            let snap = lob_sim.snapshot();
            let mut back = Sim::restore(t.clone(), &snap).unwrap_or_else(|e| {
                panic!("B4 high-lob tick {tk} (min_y={min_body_y}) rejected: {e:?}")
            });
            assert_eq!(back.state_hash(), lob_sim.state_hash());
        }
    }
    assert!(
        min_body_y < -200,
        "high lobs actually climbed past -200 px (min_body_y={min_body_y})"
    );

    // Full 4-mode shipped-book random-input roundtrip (every 16 ticks).
    high_lob_init.config.gravity = sim::GravityPreset::Normal;
    let modes: Vec<(&str, Sim)> = vec![
        (
            "duel_shipped",
            Sim::new(
                t.clone(),
                &MatchInit {
                    seed: 1001,
                    config: MatchConfig::duel(),
                    level: flat_arena(&t, 256, 160, vec![(60, 124), (196, 124)]),
                    seats: vec![
                        seat_init(&t, 0, books[0].clone()),
                        seat_init(&t, 1, books[1 % books.len()].clone()),
                    ],
                },
            )
            .unwrap(),
        ),
        (
            "ffa4_shipped",
            Sim::new(
                t.clone(),
                &MatchInit {
                    seed: 1002,
                    config: MatchConfig {
                        mode: MatchMode::FreeForAll,
                        ..MatchConfig::duel()
                    },
                    level: flat_arena(
                        &t,
                        256,
                        160,
                        vec![(40, 124), (96, 124), (160, 124), (216, 124)],
                    ),
                    seats: (0..4)
                        .map(|i| seat_init(&t, i, books[usize::from(i) % books.len()].clone()))
                        .collect(),
                },
            )
            .unwrap(),
        ),
        (
            "live6_shipped",
            Sim::new(t.clone(), &high_lob_init).unwrap(),
        ),
        (
            "open_sandbox_shipped",
            Sim::new_open_sandbox(
                t.clone(),
                &MatchInit {
                    seed: 1004,
                    config: MatchConfig {
                        mode: MatchMode::Sandbox,
                        hp: 150,
                        ..MatchConfig::duel()
                    },
                    level: flat_arena(&t, 256, 160, vec![(60, 124), (196, 124)]),
                    seats: vec![
                        seat_init(&t, 0, books[0].clone()),
                        seat_init(&t, 1, books[1 % books.len()].clone()),
                    ],
                },
            )
            .unwrap(),
        ),
    ];

    for (name, mut sim) in modes {
        let (w, h) = sim.size();
        let sb = sim.is_open_sandbox();
        for tk in 0..192u32 {
            if sb && tk % 23 == 11 {
                let s = SeatId((rng.next() % 6) as u8);
                if rng.range(2) == 0 {
                    let _ = sim.add_seat(
                        s,
                        seat_start(s.0, books[usize::from(s.0) % books.len()].clone()),
                        None,
                        &mut ev,
                    );
                } else {
                    sim.remove_seat(s);
                }
            }
            ev.clear();
            if sim.is_live() {
                let ins = [
                    random_valid_input(&mut rng, w, h, sb),
                    random_valid_input(&mut rng, w, h, sb),
                    random_valid_input(&mut rng, w, h, sb),
                    random_valid_input(&mut rng, w, h, sb),
                    random_valid_input(&mut rng, w, h, sb),
                    random_valid_input(&mut rng, w, h, sb),
                ];
                sim.tick_multi(&ins, &mut ev);
            } else {
                let inp = match sim.needs() {
                    Needs::Input(_) => random_valid_input(&mut rng, w, h, false),
                    _ => TickInput::default(),
                };
                sim.tick(inp, &mut ev);
            }
            if tk % 16 == 15 {
                let snap = sim.snapshot();
                let mut back = Sim::restore(t.clone(), &snap)
                    .unwrap_or_else(|e| panic!("{name} tick {tk}: restore failed: {e:?}"));
                assert_eq!(
                    back.state_hash(),
                    sim.state_hash(),
                    "{name} tick {tk} INV-3"
                );
            }
        }
    }
}

/// R1 (timed-fuse instant deliveries aimed off all 4 edges), R2 (`stuck >= 30` restore & Open
/// Sandbox unstick/dummy-removal), and solo-Sandbox promotion dummy trim (Polish #4).
#[test]
fn lab1_r1_r2_and_promotion_regressions() {
    let t = tables();
    let books = shipped_books(&t);
    let mut ev = Vec::new();

    // --- R1: Timed-fuse markers for instant deliveries (`runic_bridge`, beams/drills) aimed off
    // all four grid edges sit outside [0..w, 0..h] by up to full range (~380 px) and MUST
    // roundtrip cleanly through `Sim::restore`.
    {
        let timer_id = t
            .modules
            .iter()
            .find(|m| {
                matches!(
                    m.kind,
                    sim::tables::ModuleKind::Trigger(sim::tables::TriggerKind::Timer { .. })
                )
            })
            .expect("timer trigger module")
            .id
            .clone();
        let bridge_mod = t
            .modules
            .iter()
            .find(|m| {
                m.kind
                    == sim::tables::ModuleKind::Delivery(sim::tables::DeliveryKind::Construct(
                        sim::tables::ConstructShape::Bridge,
                    ))
            })
            .expect("bridge module");
        let drill_mod = t
            .modules
            .iter()
            .find(|m| {
                m.kind == sim::tables::ModuleKind::Delivery(sim::tables::DeliveryKind::Drill)
                    && !m.ultimate_only
            })
            .expect("drill module");
        let ult_drill_mod = t
            .modules
            .iter()
            .find(|m| {
                m.kind == sim::tables::ModuleKind::Delivery(sim::tables::DeliveryKind::Drill)
                    && m.ultimate_only
            })
            .unwrap_or(drill_mod);

        let make_ref = |m: &sim::tables::ModuleProps| ModuleRef {
            module: module(&t, &m.id),
            material: m.materials.first().copied(),
        };
        let spark = ModuleRef {
            module: module(&t, "spark_bolt"),
            material: None,
        };
        let timer_ref = ModuleRef {
            module: module(&t, &timer_id),
            material: None,
        };
        let fused_bridge = SpellRef(vec![make_ref(bridge_mod), timer_ref, spark]);
        let fused_drill = SpellRef(vec![make_ref(drill_mod), timer_ref, spark]);
        let fused_ult_drill = SpellRef(vec![make_ref(ult_drill_mod), timer_ref, spark]);

        let mut r1_book = books[0].clone();
        r1_book.spells[0] = fused_bridge;
        r1_book.spells[1] = fused_drill;
        r1_book.ultimates[0] = fused_ult_drill;
        validate_spellbook(&t, &r1_book).expect("R1 fused book valid");

        // Place Artificers right next to the corners so full-range instant deliveries land well
        // outside all 4 edges (x < 0, x >= w, y < 0, y >= h).
        let (w, h) = (160u16, 120u16);
        let lv = flat_arena(&t, w, h, vec![(20, 24), (140, 88)]);
        let mut sim = Sim::new_open_sandbox(
            t.clone(),
            &MatchInit {
                seed: 7001,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![seat_init(&t, 0, r1_book.clone()), seat_init(&t, 1, r1_book)],
            },
        )
        .unwrap();

        // Enable NoCooldowns for both seats.
        let nc = TickInput {
            act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            ..TickInput::default()
        };
        sim.tick_multi(&[nc, nc], &mut ev);

        let mut saw_oob_left = false;
        let mut saw_oob_right = false;
        let mut saw_oob_top = false;
        let mut saw_oob_bot = false;

        // Aim in all 4 cardinal directions with both bridge (slot 0) and ult beam/drill (slot 5).
        for &(slot, aim0, aim1) in &[
            (0u8, LEFT, RIGHT),
            (0u8, 16_384, 49_152),
            (5u8, LEFT, RIGHT),
            (5u8, 16_384, 49_152),
            (1u8, LEFT, RIGHT),
        ] {
            let in0 = TickInput {
                aim: aim0,
                act: Some(Act::Cast { slot, power: 100 }),
                ..TickInput::default()
            };
            let in1 = TickInput {
                aim: aim1,
                act: Some(Act::Cast { slot, power: 100 }),
                ..TickInput::default()
            };
            sim.tick_multi(&[in0, in1], &mut ev);
            for _ in 0..4 {
                for b in sim.bodies() {
                    if b.pos.x < 0 {
                        saw_oob_left = true;
                    }
                    if b.pos.x >= i32::from(w) {
                        saw_oob_right = true;
                    }
                    if b.pos.y < 0 {
                        saw_oob_top = true;
                    }
                    if b.pos.y >= i32::from(h) {
                        saw_oob_bot = true;
                    }
                }
                let snap = sim.snapshot();
                let mut back = Sim::restore(t.clone(), &snap)
                    .expect("R1: out-of-bounds fused marker must restore cleanly");
                assert_eq!(back.state_hash(), sim.state_hash(), "R1 restore hash match");
                sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
                back.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
                assert_eq!(
                    back.state_hash(),
                    sim.state_hash(),
                    "R1 post-restore hash match"
                );
            }
        }
        assert!(
            saw_oob_left && saw_oob_right && saw_oob_top && saw_oob_bot,
            "R1 test must actually observe OOB markers on all 4 sides: L={saw_oob_left} R={saw_oob_right} T={saw_oob_top} B={saw_oob_bot}"
        );
    }

    // --- R2a: Encased Artificer at top edge (py = 0) hitting `stuck > 30` in solo Sandbox
    // (`Sim::tick`) still restores cleanly via `Sim::restore`!
    {
        let mut lv = flat_arena(&t, 128, 96, vec![(40, 13)]);
        let stone = mat(&t, "Stone");
        // Solid stone across the full top 48 rows so `unstick` (UNSTICK_PX = 25, including its
        // downward fallback) cannot escape in any direction once (40, 13) is painted shut.
        for y in 0usize..48 {
            for x in 0usize..128 {
                lv.cells[y * 128 + x] = stone;
            }
        }
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 7002,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![seat_init(&t, 0, books[0].clone())],
            },
        )
        .unwrap();
        // Paint Stone directly over the Artificer at (40, 7) -> encases hitbox at py = 0.
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::Paint {
                    x: 40,
                    y: 7,
                    radius: 16,
                    mat: stone,
                })),
                ..TickInput::default()
            },
            &mut ev,
        );
        for _ in 0..35 {
            sim.tick(TickInput::default(), &mut ev);
        }
        // Confirm INV-6 `stuck > 30` was actually reached on the encased top-edge Artificer.
        assert!(
            sim.check_actors().is_err(),
            "R2a setup: top-edge encased artificer should hit stuck > 30"
        );
        let snap = sim.snapshot();
        let mut back = Sim::restore(t.clone(), &snap)
            .expect("R2a: snapshot with stuck > 30 must restore cleanly");
        assert_eq!(back.state_hash(), sim.state_hash());
        sim.tick(TickInput::default(), &mut ev);
        back.tick(TickInput::default(), &mut ev);
        assert_eq!(back.state_hash(), sim.state_hash());
    }

    // --- R2b: In Open Sandbox as well, an encased Artificer + dummy at py = 0 hitting stuck > 30
    // still roundtrip cleanly through `Sim::restore` without rejection (minimal R2 restore fix).
    {
        let mut lv = flat_arena(&t, 128, 96, vec![(32, 13), (96, 65)]);
        let stone = mat(&t, "Stone");
        for y in 0usize..48 {
            for x in 0usize..128 {
                lv.cells[y * 128 + x] = stone;
            }
        }
        let mut sim = Sim::new_open_sandbox(
            t.clone(),
            &MatchInit {
                seed: 7003,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![
                    seat_init(&t, 0, books[0].clone()),
                    seat_init(&t, 1, books[1 % books.len()].clone()),
                ],
            },
        )
        .unwrap();
        let paint_seal = TickInput {
            act: Some(Act::Sandbox(SandboxOp::Paint {
                x: 32,
                y: 7,
                radius: 16,
                mat: stone,
            })),
            ..TickInput::default()
        };
        let spawn_dummy = TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 88, y: 13 })),
            ..TickInput::default()
        };
        sim.tick_multi(&[paint_seal, spawn_dummy], &mut ev);
        assert_eq!(sim.artificers().len(), 3, "2 seats + 1 encased dummy");

        for _ in 0..35 {
            ev.clear();
            sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        }
        assert!(
            sim.check_actors().is_err(),
            "R2b setup: encased Open Sandbox artificer/dummy should hit stuck > 30"
        );
        let snap = sim.snapshot();
        let mut back =
            Sim::restore(t.clone(), &snap).expect("R2b: Open Sandbox stuck > 30 must restore");
        assert_eq!(back.state_hash(), sim.state_hash());
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        back.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        assert_eq!(back.state_hash(), sim.state_hash());
    }

    // --- Polish #4: Promoting a solo Sandbox with 14 dummies trims excess dummies down to 10 so
    // all 6 player seats fit cleanly via `add_seat`.
    {
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 7004,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 150,
                    ..MatchConfig::duel()
                },
                level: flat_arena(&t, 256, 160, vec![(24, 129)]),
                seats: vec![seat_init(&t, 0, books[0].clone())],
            },
        )
        .unwrap();
        assert!(!sim.is_open_sandbox());
        for i in 0..14u16 {
            sim.tick(
                TickInput {
                    act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                        x: 40 + i * 12,
                        y: 129,
                    })),
                    ..TickInput::default()
                },
                &mut ev,
            );
        }
        assert_eq!(sim.artificers().len(), 15, "1 seat + 14 dummies in solo");
        sim.enable_open_sandbox().expect("promote solo sandbox");
        assert!(sim.is_open_sandbox());
        assert_eq!(
            sim.artificers().len(),
            11,
            "promotion must trim dummies to 10 (1 seat + 10 dummies)"
        );
        for s in 1..6u8 {
            sim.add_seat(
                SeatId(s),
                seat_start(s, books[usize::from(s) % books.len()].clone()),
                None,
                &mut ev,
            )
            .unwrap_or_else(|e| panic!("seat {s} must fit after dummy trim: {e:?}"));
        }
        assert_eq!(sim.artificers().len(), 16, "all 6 seats + 10 dummies fit");
        let snap = sim.snapshot();
        let mut back = Sim::restore(t.clone(), &snap).expect("promoted sandbox restores");
        assert_eq!(back.state_hash(), sim.state_hash());
    }
}

/// Multi-module random custom spellbook roundtrip test exercising EVERY single module in
/// `content/modules.ron` (`tables.modules`) through compilation, casting, and `Sim::restore`.
#[test]
fn lab1_all_modules_random_custom_spellbooks_roundtrip() {
    use sim::tables::{DeliveryKind, ModuleKind};

    let t = tables();
    let mut covered = vec![false; t.modules.len()];
    let mut rng = FuzzRng(0xA11_B00C_2026_1213);

    let deliveries: Vec<u8> = t
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.kind, ModuleKind::Delivery(_)))
        .map(|(i, _)| i as u8)
        .collect();
    let modifiers: Vec<u8> = t
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| m.kind == ModuleKind::Modifier && m.id != "stamp_row")
        .map(|(i, _)| i as u8)
        .collect();
    let triggers: Vec<u8> = t
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.kind, ModuleKind::Trigger(_)))
        .map(|(i, _)| i as u8)
        .collect();
    let spark_id = module(&t, "spark_bolt");

    let mod_ref = |idx: u8, rng: &mut FuzzRng| -> ModuleRef {
        let m = &t.modules[usize::from(idx)];
        let material = if m.materials.is_empty() {
            None
        } else {
            Some(m.materials[rng.range(m.materials.len())])
        };
        ModuleRef {
            module: idx,
            material,
        }
    };

    // Every rune gets a cast. Pair it with other runes from the entire catalogue.
    let mut spells_to_cast = Vec::new();
    for (i, m) in t.modules.iter().enumerate() {
        if m.id == "stamp_row" {
            // A row byte belongs to a complete custom stencil. Include the
            // full range of byte values while a stamped Ball is in flight.
            let mut stamped = spell(&t, &[("ball", None), ("create_terrain", Some("Stone"))]);
            let mask = 0x00ff_81c3_e7ff_2400;
            let price = sim::spell_points(&t, &stamped.0);
            sim::set_terrain_stamp(&t, &mut stamped.0, 1, mask);
            assert_eq!(sim::terrain_stamp(&t, &stamped.0, 1), mask);
            assert_eq!(sim::spell_points(&t, &stamped.0), price);
            assert_eq!(stamped.0.len(), 10);
            covered[i] = stamped.0[2..].iter().all(|r| usize::from(r.module) == i);
            spells_to_cast.push(stamped);
            continue;
        }
        let rune = mod_ref(i as u8, &mut rng);
        let sp = match m.kind {
            ModuleKind::Delivery(_) => {
                let m1 = modifiers[rng.range(modifiers.len())];
                let m2 = modifiers[rng.range(modifiers.len())];
                SpellRef(vec![mod_ref(m1, &mut rng), mod_ref(m2, &mut rng), rune])
            }
            ModuleKind::Modifier => {
                let d = deliveries[rng.range(deliveries.len())];
                SpellRef(vec![rune, mod_ref(i as u8, &mut rng), mod_ref(d, &mut rng)])
            }
            ModuleKind::Trigger(_) => {
                let d = deliveries[rng.range(deliveries.len())];
                SpellRef(vec![
                    mod_ref(d, &mut rng),
                    rune,
                    mod_ref(spark_id, &mut rng),
                ])
            }
        };
        for mr in &sp.0 {
            covered[usize::from(mr.module)] = true;
        }
        spells_to_cast.push(sp);
    }

    // An older delivery has no Carry or Warp path. Pin the combination
    // independently of the order of the random catalogue above.
    let archived = spell(&t, &[("split_ring", None), ("meteor_orb", None)]);
    for motion in ["carry", "warp"] {
        let mixed = spell(
            &t,
            &[("split_ring", None), (motion, None), ("meteor_orb", None)],
        );
        assert_eq!(
            sim::fixture::same_cast(&t, &archived.0, &mixed.0),
            Some(true),
            "{motion}"
        );
        spells_to_cast.push(mixed);
    }

    // Add 24 extra random multi-module combinations (modifiers + triggers + stacked mods).
    for _ in 0..24 {
        let d1 = deliveries[rng.range(deliveries.len())];
        let mut seq = Vec::new();
        let n_mods = rng.range(3);
        for _ in 0..n_mods {
            seq.push(mod_ref(modifiers[rng.range(modifiers.len())], &mut rng));
        }
        seq.push(mod_ref(d1, &mut rng));
        if seq.len() <= 3 && rng.range(2) == 0 {
            seq.push(mod_ref(triggers[rng.range(triggers.len())], &mut rng));
            let d2 = deliveries[rng.range(deliveries.len())];
            seq.push(mod_ref(d2, &mut rng));
        }
        spells_to_cast.push(SpellRef(seq));
    }

    assert!(
        covered.iter().all(|&c| c),
        "all {} modules in content/modules.ron must be covered",
        t.modules.len()
    );

    // Pack spells into valid Spellbooks and cast every single one in Open Sandbox, roundtripping
    // snapshots via `Sim::restore` while projectiles, pillars, strokes, and triggers are live.
    let mut ev = Vec::new();
    let lv = flat_arena(&t, 256, 160, vec![(64, 129), (192, 129)]);
    let mut sim = Sim::new_open_sandbox(
        t.clone(),
        &MatchInit {
            seed: 8808,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                hp: 300,
                ..MatchConfig::duel()
            },
            level: lv,
            seats: vec![
                seat_init(&t, 0, t.default_spellbook.clone()),
                seat_init(&t, 1, t.default_spellbook.clone()),
            ],
        },
    )
    .unwrap();
    let nc = TickInput {
        act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
        ..TickInput::default()
    };
    sim.tick_multi(&[nc, nc], &mut ev);

    let mut total_restores = 0usize;
    for (idx, sp) in spells_to_cast.iter().enumerate() {
        let mut book = t.default_spellbook.clone();
        for s in book.spells.iter_mut().chain(&mut book.ultimates) {
            s.0.clear();
        }
        let slot = (idx % sim::SLOTS) as u8;
        *book.slot_mut(slot).unwrap().0 = sp.clone();
        assert!(sim::book_points(&t, &book) <= sim::BOOK_MAX_PTS);
        validate_spellbook(&t, &book).expect("custom spellbook validates");

        // Swap seat 0's book via `remove_seat` + `add_seat` (`hub-spec.md` §5.3).
        sim.remove_seat(SeatId(0));
        sim.add_seat(SeatId(0), seat_start(0, book), Some((80, 129)), &mut ev)
            .expect("re-add seat 0");
        sim.tick_multi(&[nc, TickInput::default()], &mut ev);

        // Only the lead shot can accept a freehand stroke.
        let is_paint =
            sp.0.iter()
                .find_map(|mr| match t.modules[usize::from(mr.module)].kind {
                    ModuleKind::Delivery(kind) => Some(kind),
                    _ => None,
                })
                == Some(DeliveryKind::Paint);
        let act = if is_paint {
            Act::CastStroke {
                slot,
                stroke: Stroke::from_slice(&[(80, 110), (110, 100), (140, 110)]).unwrap(),
            }
        } else {
            Act::Cast { slot, power: 100 }
        };
        let aim = match idx % 6 {
            0 => RIGHT,
            1 => UP_RIGHT,
            2 => 16_384,
            3 => LEFT,
            4 => 49_152,
            _ => (rng.next() & 0xFFFF) as u16,
        };
        let cast_in = TickInput {
            aim,
            act: Some(act),
            ..TickInput::default()
        };
        ev.clear();
        sim.tick_multi(&[cast_in, TickInput::default()], &mut ev);
        assert!(
            ev.iter()
                .any(|e| matches!(e, SimEvent::Cast {slot: s, ..} if *s == slot)),
            "custom spell #{idx} failed to cast: {ev:?}"
        );

        for sub in 0..8u32 {
            if sub % 4 == 0 {
                let snap = sim.snapshot();
                let mut back = Sim::restore(t.clone(), &snap).unwrap_or_else(|e| {
                    panic!("custom spell #{idx} {sp:?} sub {sub} restore failed: {e:?}")
                });
                assert_eq!(back.state_hash(), sim.state_hash());
                sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
                back.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
                assert_eq!(
                    back.state_hash(),
                    sim.state_hash(),
                    "custom spell #{idx} {sp:?} diverged after restoring substep {sub}"
                );
                total_restores += 1;
            } else {
                sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
            }
        }
    }
    assert!(total_restores >= t.modules.len());
}

// ========================================================================= Sim::restore Security & 50,000-Iteration Mutation Fuzzer

fn build_rich_seed_snapshots(t: &Arc<Tables>) -> Vec<(&'static str, Vec<u8>)> {
    let mut out = Vec::new();
    let books = shipped_books(t);
    let mut ev = Vec::new();

    // Seed 1: Compact 128x96 Turn-Based mid-explosion & chain reactions.
    {
        let mut lv = flat_arena(t, 128, 96, vec![(32, 62), (96, 62)]);
        let gp = mat(t, "Gunpowder");
        for y in 58usize..66 {
            for x in 56usize..72 {
                lv.cells[y * 128 + x] = gp;
            }
        }
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 10,
                config: MatchConfig::duel(),
                level: lv,
                seats: vec![
                    seat_init(t, 0, books[0].clone()),
                    seat_init(t, 1, books[1 % books.len()].clone()),
                ],
            },
        )
        .unwrap();
        while !matches!(sim.needs(), Needs::Input(_)) {
            sim.tick(TickInput::default(), &mut ev);
        }
        sim.tick(
            TickInput {
                aim: 62_000,
                act: Some(Act::Cast { slot: 0, power: 70 }),
                ..TickInput::default()
            },
            &mut ev,
        );
        for _ in 0..8 {
            sim.tick(TickInput::default(), &mut ev);
        }
        out.push(("tb_mid_explosion", sim.snapshot()));
    }

    // Seed 2: Compact 128x96 Open Sandbox mid-stroke (`Mode::Pen` + `LiveStroke`).
    {
        let mut paint_book = t.default_spellbook.clone();
        let pm = t
            .modules
            .iter()
            .enumerate()
            .find(|(_, m)| {
                matches!(
                    m.kind,
                    sim::tables::ModuleKind::Delivery(sim::tables::DeliveryKind::Paint)
                ) && !m.ultimate_only
            })
            .expect("paint module");
        paint_book.spells[0] = SpellRef(vec![ModuleRef {
            module: pm.0 as u8,
            material: pm.1.materials.first().copied(),
        }]);
        let lv = flat_arena(t, 128, 96, vec![(32, 62), (96, 62)]);
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 20,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![
                    seat_init(t, 0, paint_book),
                    seat_init(t, 1, t.default_spellbook.clone()),
                ],
            },
        )
        .unwrap();
        let stroke = Stroke::from_slice(&[(45, 55), (105, 55)]).unwrap();
        sim.tick_multi(
            &[
                TickInput {
                    aim: RIGHT,
                    act: Some(Act::CastStroke { slot: 0, stroke }),
                    ..TickInput::default()
                },
                TickInput::default(),
            ],
            &mut ev,
        );
        sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        out.push(("sandbox_mid_stroke", sim.snapshot()));
    }

    // Seed 3: Compact 128x96 mid-burrow (`Behaviour::Burrow`) + mid-pillar (`Mode::Pillar`).
    {
        let mut tf_book = t.default_spellbook.clone();
        if let Some(bm) = t.modules.iter().position(|m| m.id == "burrow_mole") {
            tf_book.spells[0] = SpellRef(vec![
                ModuleRef {
                    module: bm as u8,
                    material: None,
                },
                ModuleRef {
                    module: module(t, "spark_bolt"),
                    material: None,
                },
            ]);
        }
        if let Some(ep) = t.modules.iter().position(|m| m.id == "earth_pillar") {
            let m = &t.modules[ep];
            tf_book.spells[1] = SpellRef(vec![ModuleRef {
                module: ep as u8,
                material: m.materials.first().copied(),
            }]);
        }
        let mut lv = flat_arena(t, 128, 96, vec![(24, 62), (104, 62)]);
        let stone = mat(t, "Stone");
        for y in 40usize..66 {
            for x in 46usize..74 {
                lv.cells[y * 128 + x] = stone;
            }
        }
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 30,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![seat_init(t, 0, tf_book.clone()), seat_init(t, 1, tf_book)],
            },
        )
        .unwrap();
        sim.tick_multi(
            &[
                TickInput {
                    aim: RIGHT,
                    act: Some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..TickInput::default()
                },
                TickInput {
                    aim: 50_000,
                    act: Some(Act::Cast { slot: 1, power: 60 }),
                    ..TickInput::default()
                },
            ],
            &mut ev,
        );
        for _ in 0..8 {
            sim.tick_multi(&[TickInput::default(), TickInput::default()], &mut ev);
        }
        out.push(("sandbox_burrow_pillar", sim.snapshot()));
    }

    // Seed 4: 6-seat Live Trial mid-battle on 192x128.
    {
        let spawns = vec![
            (24, 92),
            (54, 92),
            (84, 92),
            (114, 92),
            (144, 92),
            (168, 92),
        ];
        let lv = flat_arena(t, 192, 128, spawns);
        let seats = (0..6)
            .map(|i| seat_init(t, i, books[usize::from(i) % books.len()].clone()))
            .collect();
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 40,
                config: MatchConfig {
                    mode: MatchMode::Live,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats,
            },
        )
        .unwrap();
        for tk in 0..15 {
            let mut ins = [TickInput::default(); 6];
            for (s, inp) in ins.iter_mut().enumerate() {
                inp.buttons = if (tk + s) % 3 == 0 {
                    buttons::RIGHT
                } else {
                    buttons::LEFT
                };
                inp.aim = (s as u16)
                    .wrapping_mul(8192)
                    .wrapping_add((tk as u16).wrapping_mul(512));
                if tk == s {
                    inp.act = Some(Act::Cast { slot: 0, power: 70 });
                }
            }
            sim.tick_multi(&ins, &mut ev);
        }
        out.push(("live_6seat_battle", sim.snapshot()));
    }

    out
}

#[test]
fn lab1_restore_security_adversarial_unit_tests() {
    let t = tables();
    // Empty, garbage, oversized (> 4 MiB).
    assert_eq!(
        Sim::restore(t.clone(), &[]).unwrap_err(),
        RestoreError::Malformed
    );
    assert_eq!(
        Sim::restore(t.clone(), &[0xFF; 64]).unwrap_err(),
        RestoreError::Malformed
    );
    let huge = vec![0u8; 4 * 1024 * 1024 + 16];
    assert_eq!(
        Sim::restore(t.clone(), &huge).unwrap_err(),
        RestoreError::Malformed
    );

    let seeds = build_rich_seed_snapshots(&t);
    for (name, snap) in &seeds {
        // Exact round-trip succeeds.
        let mut s = Sim::restore(t.clone(), snap)
            .unwrap_or_else(|e| panic!("seed {name} failed restore: {e:?}"));
        s.check_cells().expect("INV-4");
        s.check_actors().expect("INV-5/6/8");
        let _ = s.state_hash();

        // Trailing byte rejected!
        let mut ext = snap.clone();
        ext.push(0);
        assert_eq!(
            Sim::restore(t.clone(), &ext).unwrap_err(),
            RestoreError::Malformed,
            "{name}: trailing byte must be rejected"
        );

        // Truncated rejected!
        assert_eq!(
            Sim::restore(t.clone(), &snap[..snap.len() - 1]).unwrap_err(),
            RestoreError::Malformed,
            "{name}: truncation must be rejected"
        );

        // Wrong sim_version rejected!
        let mut bad_ver = snap.clone();
        bad_ver[0] ^= 1;
        assert!(matches!(
            Sim::restore(t.clone(), &bad_ver),
            Err(RestoreError::SimVersion { .. } | RestoreError::Malformed)
        ));
    }
}

/// Deterministic xorshift64* PRNG for the 50,000-iteration mutation fuzzer.
struct FuzzRng(u64);

impl FuzzRng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn range(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() as usize) % n
        }
    }
}

fn random_valid_input(rng: &mut FuzzRng, w: u16, h: u16, sandbox: bool) -> TickInput {
    let buttons = (rng.next() as u8) & 0x1F;
    let aim = (rng.next() & 0xFFFF) as u16;
    let act = match rng.range(24) {
        0 => Some(Act::Cast {
            slot: rng.range(7) as u8,
            power: (rng.range(100) + 1) as u8,
        }),
        1 => Some(Act::Swift {
            power: (rng.range(100) + 1) as u8,
        }),
        2 => Some(Act::EndTurn),
        3 if sandbox => Some(Act::Sandbox(SandboxOp::Paint {
            x: rng.range(usize::from(w.max(1))) as u16,
            y: rng.range(usize::from(h.max(1))) as u16,
            mat: MatId(rng.range(8) as u8),
            radius: rng.range(5) as u8,
        })),
        4 if sandbox => Some(Act::Sandbox(SandboxOp::NoCooldowns(rng.range(2) == 0))),
        5 => {
            let p0 = (
                rng.range(usize::from(w.max(1))) as u16,
                rng.range(usize::from(h.max(1))) as u16,
            );
            let p1 = (
                rng.range(usize::from(w.max(1))) as u16,
                rng.range(usize::from(h.max(1))) as u16,
            );
            Stroke::from_slice(&[p0, p1]).map(|stroke| Act::CastStroke {
                slot: rng.range(7) as u8,
                stroke,
            })
        }
        _ => None,
    };
    TickInput { buttons, aim, act }
}

#[test]
fn lab1_restore_mutation_fuzzer_50000() {
    let t = tables();
    let seeds = build_rich_seed_snapshots(&t);
    let mut rng = FuzzRng(0x5EED_F022_C0DE_5000);

    const ITERATIONS: usize = 50_000;
    const SURVIVE_TICKS: u32 = 600;
    let mut rejected = 0usize;
    let mut accepted = 0usize;
    let mut buf = Vec::with_capacity(128 * 1024);
    let mut ev = Vec::new();

    for iter in 0..ITERATIONS {
        buf.clear();
        let (_, base) = &seeds[rng.range(seeds.len())];
        let mode = iter % 10;
        match mode {
            // 0..=3: Targeted trailer mutations (last 4 KiB where books/artificers/bodies/strokes/effects/turn/live live!).
            0..=3 => {
                buf.extend_from_slice(base);
                let tail_start = buf.len().saturating_sub(4096);
                let tail_len = buf.len() - tail_start;
                let flips = 1 + rng.range(4);
                for _ in 0..flips {
                    let pos = tail_start + rng.range(tail_len);
                    match rng.range(4) {
                        0 => buf[pos] ^= 1u8 << rng.range(8),
                        1 => buf[pos] = rng.next() as u8,
                        2 => buf[pos] = 0xFF,
                        _ => buf[pos] = 0x00,
                    }
                }
            }
            // 4..=5: Uniform random bit/byte flips anywhere in the snapshot.
            4..=5 => {
                buf.extend_from_slice(base);
                let flips = 1 + rng.range(8);
                for _ in 0..flips {
                    let pos = rng.range(buf.len());
                    buf[pos] ^= 1u8 << rng.range(8);
                }
            }
            // 6: Random truncation.
            6 => {
                let cut = rng.range(base.len());
                buf.extend_from_slice(&base[..cut]);
            }
            // 7: Random extension (trailing bytes).
            7 => {
                buf.extend_from_slice(base);
                let extra = 1 + rng.range(32);
                for _ in 0..extra {
                    buf.push(rng.next() as u8);
                }
            }
            // 8: Cross-snapshot splice.
            8 => {
                let (_, other) = &seeds[rng.range(seeds.len())];
                let split_a = rng.range(base.len().max(1));
                let split_b = rng.range(other.len().max(1));
                buf.extend_from_slice(&base[..split_a]);
                buf.extend_from_slice(&other[split_b..]);
            }
            // 9: Pure random garbage (including valid header prefix half the time).
            _ => {
                let len = rng.range(512);
                if rng.range(2) == 0 && base.len() >= 16 {
                    buf.extend_from_slice(&base[..16]);
                }
                for _ in 0..len {
                    buf.push(rng.next() as u8);
                }
            }
        }

        match Sim::restore(t.clone(), &buf) {
            Err(_) => {
                rejected += 1;
            }
            Ok(mut sim) => {
                accepted += 1;
                // Hard rule: immediate INV-4, INV-5, INV-8.
                sim.check_cells().unwrap_or_else(|v| {
                    panic!("iter {iter}: accepted snapshot failed immediate INV-4: {v:?}")
                });
                if let Err(e) = sim.check_actors() {
                    // R2: `Sim::restore` intentionally does not reject saturating `stuck > 30`
                    // (INV-6); INV-5/8/12 must NEVER fail immediately on restore.
                    assert!(
                        e.contains("INV-6"),
                        "iter {iter}: accepted snapshot failed immediate INV-5/8: {e}"
                    );
                }

                // Must survive 600 ticks of random valid inputs without panicking or breaking INV-4/5/8!
                let (w, h) = sim.size();
                let is_sb = sim.turn().phase == TurnPhase::Sandbox;
                for tk in 0..SURVIVE_TICKS {
                    ev.clear();
                    if sim.is_live() {
                        let ins = [
                            random_valid_input(&mut rng, w, h, is_sb),
                            random_valid_input(&mut rng, w, h, is_sb),
                            random_valid_input(&mut rng, w, h, is_sb),
                            random_valid_input(&mut rng, w, h, is_sb),
                            random_valid_input(&mut rng, w, h, is_sb),
                            random_valid_input(&mut rng, w, h, is_sb),
                        ];
                        sim.tick_multi(&ins, &mut ev);
                    } else {
                        let inp = random_valid_input(&mut rng, w, h, is_sb);
                        sim.tick(inp, &mut ev);
                    }
                    if tk % 60 == 59 || tk + 1 == SURVIVE_TICKS {
                        sim.check_cells().unwrap_or_else(|v| {
                            panic!("iter {iter} tick {tk}: INV-4 violated: {v:?}")
                        });
                        if let Err(e) = sim.check_actors() {
                            // Note: INV-6 stuck>30 can theoretically happen if a mutated cell
                            // encased an artificer in solid bedrock; INV-4/5/8 must NEVER fail!
                            assert!(
                                e.contains("INV-6"),
                                "iter {iter} tick {tk}: INV-5/8 violated: {e}"
                            );
                        }
                    }
                }
                let _ = sim.state_hash();
            }
        }
    }

    assert_eq!(rejected + accepted, ITERATIONS);
    eprintln!(
        "FUZZ_SUMMARY: iterations={ITERATIONS} rejected={rejected} accepted_and_survived_600_ticks={accepted}"
    );
}

// ========================================================================= INV-2 Determinism Trail

#[test]
fn live1_lab1_inv2_determinism_trail() {
    let t = tables();
    let books = shipped_books(&t);
    let levels = content::builtin::levels().expect("levels");
    let (_, apoth) = levels
        .iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .expect("drowned_apothecary");

    let run_all = || -> Vec<(&'static str, u64)> {
        let mut hashes = Vec::new();
        let mut ev = Vec::new();

        // (a) Turn-Based seeds 1, 7, 42.
        for (label, seed) in [("tb_seed_1", 1u64), ("tb_seed_7", 7), ("tb_seed_42", 42)] {
            let seats = vec![
                content::LocalSeat {
                    team: TeamId(0),
                    spellbook: books[0].clone(),
                    skin: None,
                },
                content::LocalSeat {
                    team: TeamId(1),
                    spellbook: books[1 % books.len()].clone(),
                    skin: None,
                },
            ];
            let (start, blobs) =
                content::local_start(seed, MatchConfig::duel(), apoth, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &t).unwrap();
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            for tk in 0..300u32 {
                let inp = match sim.needs() {
                    Needs::Input(_) => TickInput {
                        buttons: if tk % 5 < 2 {
                            buttons::RIGHT
                        } else {
                            buttons::LEFT
                        },
                        aim: ((tk * 733) & 0xFFFF) as u16,
                        act: (tk % 45 == 44).then_some(Act::Cast {
                            slot: (tk % 3) as u8,
                            power: 70,
                        }),
                    },
                    _ => TickInput::default(),
                };
                sim.tick(inp, &mut ev);
                ev.clear();
            }
            hashes.push((label, sim.state_hash()));
        }

        // (b) 6-seat Live Trial (300 ticks).
        {
            let spawns = vec![
                (64, 250),
                (144, 250),
                (224, 250),
                (304, 250),
                (384, 250),
                (448, 250),
            ];
            let lv = flat_arena(&t, 512, 288, spawns);
            let seats = (0..6)
                .map(|i| seat_init(&t, i, books[usize::from(i) % books.len()].clone()))
                .collect();
            let mut sim = Sim::new(
                t.clone(),
                &MatchInit {
                    seed: 777,
                    config: MatchConfig {
                        mode: MatchMode::Live,
                        hp: 300,
                        ..MatchConfig::duel()
                    },
                    level: lv,
                    seats,
                },
            )
            .unwrap();
            for tk in 0..300u32 {
                let mut ins = [TickInput::default(); 6];
                for (s, inp) in ins.iter_mut().enumerate() {
                    inp.buttons = if (tk as usize + s) % 4 < 2 {
                        buttons::RIGHT
                    } else {
                        buttons::LEFT
                    };
                    inp.aim = (((s as u32) * 9000 + tk * 317) & 0xFFFF) as u16;
                    if (tk + s as u32) % 40 == 5 {
                        inp.act = Some(Act::Cast {
                            slot: ((tk as usize + s) % 3) as u8,
                            power: 75,
                        });
                    }
                }
                sim.tick_multi(&ins, &mut ev);
                ev.clear();
            }
            sim.check_cells().expect("live INV-4");
            sim.check_actors().expect("live INV-5/6/8");
            hashes.push(("live_6seat_300t", sim.state_hash()));
        }

        // (c) Dynamic Open Sandbox: add_seat / remove_seat / slot reuse / snapshot+restore round-trip.
        {
            let lv = flat_arena(&t, 512, 288, vec![]);
            let mut sim = Sim::new_open_sandbox(
                t.clone(),
                &MatchInit {
                    seed: 999,
                    config: MatchConfig {
                        mode: MatchMode::Sandbox,
                        hp: 200,
                        ..MatchConfig::duel()
                    },
                    level: lv,
                    seats: vec![],
                },
            )
            .unwrap();
            let _ = sim
                .add_seat(
                    SeatId(0),
                    seat_start(0, books[0].clone()),
                    Some((100, 250)),
                    &mut ev,
                )
                .unwrap();
            let _ = sim
                .add_seat(
                    SeatId(1),
                    seat_start(1, books[1 % books.len()].clone()),
                    Some((250, 250)),
                    &mut ev,
                )
                .unwrap();
            let _ = sim
                .add_seat(
                    SeatId(2),
                    seat_start(2, books[2 % books.len()].clone()),
                    None,
                    &mut ev,
                )
                .unwrap();
            for tk in 0..100u32 {
                let mut ins = [TickInput::default(); 6];
                for (s, inp) in ins.iter_mut().enumerate().take(3) {
                    inp.aim = (s as u16)
                        .wrapping_mul(12_000)
                        .wrapping_add((tk as u16).wrapping_mul(400));
                    if tk % 30 == s as u32 {
                        inp.act = Some(Act::Cast { slot: 0, power: 65 });
                    }
                }
                sim.tick_multi(&ins, &mut ev);
                ev.clear();
            }
            // Remove seat 1, snapshot/restore, then reuse slot 1 + add seat 4!
            sim.remove_seat(SeatId(1));
            let snap = sim.snapshot();
            let mut sim = Sim::restore(t.clone(), &snap).expect("restore open sandbox");
            let _ = sim
                .add_seat(
                    SeatId(1),
                    seat_start(1, books[0].clone()),
                    Some((350, 250)),
                    &mut ev,
                )
                .unwrap();
            let _ = sim
                .add_seat(
                    SeatId(4),
                    seat_start(4, books[1 % books.len()].clone()),
                    Some((420, 250)),
                    &mut ev,
                )
                .unwrap();
            for tk in 100..250u32 {
                let mut ins = [TickInput::default(); 6];
                for s in [0usize, 1, 2, 4] {
                    ins[s].buttons = if (tk as usize + s).is_multiple_of(2) {
                        buttons::LEFT
                    } else {
                        buttons::RIGHT
                    };
                    ins[s].aim = (s as u16)
                        .wrapping_mul(7000)
                        .wrapping_add((tk as u16).wrapping_mul(250));
                    if tk % 35 == s as u32 {
                        ins[s].act = Some(Act::Cast { slot: 0, power: 80 });
                    }
                }
                sim.tick_multi(&ins, &mut ev);
                ev.clear();
            }
            sim.check_cells().expect("lab INV-4");
            sim.check_actors().expect("lab INV-5/6/8");
            hashes.push(("lab_dynamic_restore_250t", sim.state_hash()));
        }

        hashes
    };

    let a = run_all();
    let b = run_all();
    assert_eq!(SIM_VERSION, 39);
    assert_eq!(a, b, "INV-1: repeat runs must match");
    let line: Vec<String> = a.iter().map(|(k, h)| format!("{k}={h:016x}")).collect();
    eprintln!("INV2_TRAIL: sim_version={SIM_VERSION} {}", line.join(" "));
}

// ========================================================================= Benchmarks & Snapshot Sizes (run --release -- --ignored --nocapture)

#[test]
#[ignore]
fn live1_lab1_benchmarks_and_snapshot_sizes() {
    let t = tables();
    let books = shipped_books(&t);
    let mut ev = Vec::new();

    eprintln!("=== LIVE-1 CONTINUOUS-CASTING BENCHMARKS (LIVE_CELL_BUDGET={LIVE_CELL_BUDGET}) ===");
    eprintln!("map,seats,budget,ticks,mean_ms,p95_ms,p99_ms,max_ms,mean_awake_chunks");

    for &(map_name, w, h) in &[
        ("S_512x288", 512u16, 288u16),
        ("M_768x432", 768u16, 432u16),
        ("L_1024x576", 1024u16, 576u16),
    ] {
        for &n_seats in &[2u8, 4u8, 6u8] {
            for &budget in &[LIVE_CELL_BUDGET, 16_384u32, u32::MAX] {
                // Only run budget sweep on 6 seats to keep total time crisp.
                if budget != LIVE_CELL_BUDGET && n_seats != 6 {
                    continue;
                }
                let mut lv = flat_arena(&t, w, h, vec![]);
                let sand = mat(&t, "Sand");
                let oil = mat(&t, "Oil");
                let water = mat(&t, "Water");
                // Realistic rich terrain with pockets of sand/water/oil to churn during continuous casting.
                for y in (h / 3)..(h - 30) {
                    if (y / 24) % 2 == 0 {
                        continue;
                    }
                    for x in 20..(w - 20) {
                        if (x / 64) % 3 == 1 {
                            lv.cells[usize::from(y) * usize::from(w) + usize::from(x)] =
                                match (x + y) % 5 {
                                    0 => oil,
                                    1 => water,
                                    _ => sand,
                                };
                        }
                    }
                }
                let spawns: Vec<(u16, u16)> = (0..n_seats)
                    .map(|i| {
                        let x = 48 + (w - 96) * u16::from(i) / u16::from((n_seats - 1).max(1));
                        (x, h / 4)
                    })
                    .collect();
                lv.spawns = spawns;
                let seats = (0..n_seats)
                    .map(|i| seat_init(&t, i, books[usize::from(i) % books.len()].clone()))
                    .collect();
                let mut sim = Sim::new(
                    t.clone(),
                    &MatchInit {
                        seed: 1234 + u64::from(w) + u64::from(n_seats),
                        config: MatchConfig {
                            mode: MatchMode::Live,
                            hp: 5000,
                            ..MatchConfig::duel()
                        },
                        level: lv,
                        seats,
                    },
                )
                .unwrap();
                sim.set_live_cell_budget(budget);

                const WARMUP: u32 = 30;
                const TICKS: u32 = 240;
                let mut times_us = Vec::with_capacity(TICKS as usize);
                let mut awake_sum = 0u64;

                for tk in 0..(WARMUP + TICKS) {
                    let mut ins = [TickInput::default(); 6];
                    for (s, inp) in ins.iter_mut().enumerate().take(usize::from(n_seats)) {
                        inp.buttons = if (tk as usize + s) % 20 < 10 {
                            buttons::RIGHT
                        } else {
                            buttons::LEFT
                        };
                        inp.aim = (((s as u32) * 10_000 + tk * 419) & 0xFFFF) as u16;
                        if (tk + s as u32 * 7).is_multiple_of(18) {
                            inp.act = Some(Act::Cast {
                                slot: ((tk as usize + s) % 5) as u8,
                                power: 80,
                            });
                        }
                    }
                    let t0 = Instant::now();
                    sim.tick_multi(&ins, &mut ev);
                    let dt = t0.elapsed().as_micros() as u64;
                    ev.clear();
                    if tk >= WARMUP {
                        times_us.push(dt);
                        awake_sum += u64::from(sim.stats().awake_chunks);
                    }
                }
                times_us.sort_unstable();
                let mean_ms =
                    (times_us.iter().sum::<u64>() as f64) / (times_us.len() as f64) / 1000.0;
                let p95_ms = times_us[(times_us.len() * 95) / 100] as f64 / 1000.0;
                let p99_ms = times_us[(times_us.len() * 99) / 100] as f64 / 1000.0;
                let max_ms = *times_us.last().unwrap() as f64 / 1000.0;
                let mean_chunks = (awake_sum as f64) / (TICKS as f64);
                let b_label = if budget == u32::MAX {
                    "unbounded".to_string()
                } else {
                    budget.to_string()
                };
                eprintln!(
                    "{map_name},{n_seats},{b_label},{TICKS},{mean_ms:.3},{p95_ms:.3},{p99_ms:.3},{max_ms:.3},{mean_chunks:.1}"
                );
            }
        }
    }

    eprintln!("=== LAB-1 SNAPSHOT SIZES & SERIALIZE / COMPRESS / RESTORE TIMINGS ===");
    eprintln!(
        "map,raw_bytes,zlib_lvl1_bytes,zlib_lvl6_bytes,snap_ms,compress_lvl1_ms,compress_lvl6_ms,decompress_ms,restore_ms"
    );
    for &(map_name, w, h) in &[("S_512x288", 512u16, 288u16), ("M_768x432", 768u16, 432u16)] {
        let mut lv = flat_arena(&t, w, h, vec![(80, h - 40), (w - 80, h - 40)]);
        let stone = mat(&t, "Stone");
        let wood = mat(&t, "Wood");
        let water = mat(&t, "Water");
        let sand = mat(&t, "Sand");
        // Realistic mid-match arena with platforms, water pool, and fallen debris.
        for y in (h / 2)..(h - 30) {
            for x in 16..(w - 16) {
                let idx = usize::from(y) * usize::from(w) + usize::from(x);
                if y > h - 60 && x > w / 3 && x < 2 * w / 3 {
                    lv.cells[idx] = water;
                } else if (x / 40 + y / 30) % 4 == 0 {
                    lv.cells[idx] = if y % 3 == 0 { wood } else { stone };
                } else if y > h - 45 {
                    lv.cells[idx] = sand;
                }
            }
        }
        let mut sim = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 55,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv,
                seats: vec![
                    seat_init(&t, 0, books[0].clone()),
                    seat_init(&t, 1, books[1 % books.len()].clone()),
                ],
            },
        )
        .unwrap();
        for tk in 0..60u32 {
            let ins = [
                TickInput {
                    aim: 4000,
                    act: (tk % 20 == 0).then_some(Act::Cast { slot: 0, power: 70 }),
                    ..TickInput::default()
                },
                TickInput {
                    aim: 28000,
                    act: (tk % 20 == 10).then_some(Act::Cast { slot: 0, power: 70 }),
                    ..TickInput::default()
                },
            ];
            sim.tick_multi(&ins, &mut ev);
            ev.clear();
        }
        let t0 = Instant::now();
        let raw = sim.snapshot();
        let snap_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let z1 = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1);
        let c1_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let z6 = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        let c6_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t3 = Instant::now();
        let inflated =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&z6, 4 * 1024 * 1024)
                .expect("inflate");
        let dec_ms = t3.elapsed().as_secs_f64() * 1000.0;

        let t4 = Instant::now();
        let mut restored = Sim::restore(t.clone(), &inflated).expect("restore");
        let res_ms = t4.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(restored.state_hash(), sim.state_hash());

        eprintln!(
            "{map_name},{},{},{},{snap_ms:.3},{c1_ms:.3},{c6_ms:.3},{dec_ms:.3},{res_ms:.3}",
            raw.len(),
            z1.len(),
            z6.len(),
        );
    }

    eprintln!("=== M1 RESPAWN_SNAP & RESPAWN_FALLBACK LATENCY (S & M MAPS) ===");
    eprintln!("map,scenario,iters,mean_us,max_us");
    let lava = mat(&t, "Lava");
    for &(map_name, w, h) in &[("S_512x288", 512u16, 288u16), ("M_768x432", 768u16, 432u16)] {
        // 1. Typical populated arena (open + enemies).
        let lv_open = flat_arena(&t, w, h, vec![(80, h - 40), (w - 80, h - 40)]);
        let sim_open = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 70,
                config: MatchConfig {
                    mode: MatchMode::Live,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv_open,
                seats: vec![
                    seat_init(&t, 0, books[0].clone()),
                    seat_init(&t, 1, books[1 % books.len()].clone()),
                ],
            },
        )
        .unwrap();

        // 2. Worst-case all-lava arena (forces full scan across every column & all 3 gap tiers!).
        let mut lv_lava = Level::flat(w, h);
        for c in &mut lv_lava.cells {
            *c = lava;
        }
        lv_lava.spawns = vec![(80, 40), (w - 80, 40)];
        let sim_lava = Sim::new(
            t.clone(),
            &MatchInit {
                seed: 71,
                config: MatchConfig {
                    mode: MatchMode::Live,
                    hp: 200,
                    ..MatchConfig::duel()
                },
                level: lv_lava,
                seats: vec![
                    seat_init(&t, 0, books[0].clone()),
                    seat_init(&t, 1, books[1 % books.len()].clone()),
                ],
            },
        )
        .unwrap();

        const ITERS: u32 = 200;
        for (label, sim_ref, is_fallback, pt) in [
            ("snap_open_hit", &sim_open, false, (w / 2, h - 45)),
            ("snap_open_near_floor", &sim_open, false, (w / 2, h - 25)),
            ("fallback_open", &sim_open, true, (0, 0)),
            ("snap_all_lava_worst", &sim_lava, false, (w / 2, h / 2)),
            ("fallback_all_lava_worst", &sim_lava, true, (0, 0)),
        ] {
            let mut sum_us = 0u128;
            let mut max_us = 0u128;
            for _ in 0..ITERS {
                let t0 = Instant::now();
                if is_fallback {
                    let _ = sim_ref.respawn_fallback(ArtificerId(0));
                } else {
                    let _ = sim_ref.respawn_snap(ArtificerId(0), pt.0, pt.1);
                }
                let dt = t0.elapsed().as_micros();
                sum_us += dt;
                max_us = max_us.max(dt);
            }
            let mean_us = (sum_us as f64) / f64::from(ITERS);
            eprintln!("{map_name},{label},{ITERS},{mean_us:.1},{max_us}");
        }
    }
}

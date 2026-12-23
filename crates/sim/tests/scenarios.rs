//! A2 scenario tests: artificers, bodies and the turn machine through the public API only.
//!
//! Tables: the Phase 1 stub plus a lobbed bomb (CD §3.3 numbers, B1's `bomb` blast) and a Wet
//! stain on water, so these run without `content`. `crates/content/tests/a2_scenarios.rs`
//! repeats the key ones on the shipped content.

use std::sync::Arc;

use sim::tables::{
    BlastProps, DeliveryKind, ModuleKind, ModuleProps, ModuleStats, StainProps, StatusKind,
};
use sim::{
    Act, ArtificerId, DamageCause, DamageKind, FX_ONE, Level, MatId, MatchConfig, MatchInit,
    MatchMode, ModuleRef, Needs, Outcome, PhaseTicks, RejectReason, SandboxOp, SeatId, SeatInit,
    Sim, SimEvent, SpellRef, Spellbook, Stroke, Tables, TeamId, TickInput, TombstoneMask,
    TurnPhase, UtilityId, buttons,
};

const BEDROCK: MatId = MatId(1);
const STONE: MatId = MatId(2);
const WATER: MatId = MatId(9);
const W: u16 = 512;
const H: u16 = 288;
/// `first_seat(2, 2) == 0`: seat 0 moves first.
const SEED: u64 = 2;

fn tables() -> Arc<Tables> {
    let mut t = Tables::phase1_stub();
    t.blasts.push(BlastProps {
        name: "bomb".into(),
        radius: 9,
        power: 120,
        damage: 12,
        impulse: 4 * FX_ONE,
        debris: None,
        ignite_pct: 0,
        halo_spawn: None,
        shatter: false,
    });
    t.modules.push(ModuleProps {
        id: "lobbed_bomb".into(),
        kind: ModuleKind::Delivery(DeliveryKind::Lob),
        pts: 3,
        stats: ModuleStats {
            damage: 24,
            speed: 1408, // 5.5 px/tick
            gravity_pct: 100,
            wind_pct: 100,
            blast: Some(1),
            ..ModuleStats::default()
        },
        mods: Vec::new(),
        behaviours: Vec::new(),
        materials: Vec::new(),
        ultimate_only: false,
    });
    let mut heavy = t.modules[1].clone();
    heavy.id = "heavy_bomb".into();
    heavy.pts = 7;
    t.modules.push(heavy);
    t.materials[usize::from(WATER.0)].stain = Some(StainProps {
        kind: StatusKind::Wet,
        rate: 10,
    });
    t.default_spellbook = book();
    Arc::new(t)
}

/// Spell 0: lobbed bomb (3 pts, 0 CD); spell 2: a heavy bomb (7 pts, 2 CD); spells 1, 3: spark bolt
/// (1 pt, 0 CD).
fn book() -> Spellbook {
    let m = |module| {
        SpellRef(vec![ModuleRef {
            module,
            material: None,
        }])
    };
    Spellbook {
        name: "Test".into(),
        spell_names: Default::default(),
        spells: [m(1), m(0), m(2), m(0), m(0)],
        ultimates: [m(0), m(0)],
        swift: UtilityId(0),
    }
}

fn config(hp: u16, action: u32) -> MatchConfig {
    MatchConfig {
        hp,
        phase_ticks: PhaseTicks {
            action: Some(action),
            ..PhaseTicks::default()
        },
        sudden_death: sim::SuddenDeath {
            calamity: None,
            start_round: 8,
        },
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    }
}

/// A flat level (bedrock floor on the last row) with the given spawns (feet positions).
fn level(spawns: Vec<(u16, u16)>) -> Level {
    Level {
        spawns,
        ..Level::flat(W, H)
    }
}

fn set(level: &mut Level, x0: u16, y0: u16, x1: u16, y1: u16, mat: MatId) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            level.cells[usize::from(y) * usize::from(W) + usize::from(x)] = mat;
        }
    }
}

fn duel(level: Level, cfg: MatchConfig) -> Sim {
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: cfg,
        level,
        seats: vec![seat(0), seat(1)],
    };
    Sim::new(tables(), &init).expect("valid init")
}

fn press(b: u8) -> TickInput {
    TickInput {
        buttons: b,
        ..TickInput::default()
    }
}

fn act(a: Act, aim: u16) -> TickInput {
    TickInput {
        buttons: 0,
        aim,
        act: Some(a),
    }
}

/// Ticks with `input` on interactive ticks (default otherwise) until `done` or `max` ticks.
/// Returns every event. Checks INV-4/5 every tick.
fn run(
    sim: &mut Sim,
    max: u32,
    mut input: impl FnMut(&Sim) -> TickInput,
    mut done: impl FnMut(&Sim, &[SimEvent]) -> bool,
) -> Vec<SimEvent> {
    let mut all = Vec::new();
    for _ in 0..max {
        let i = match sim.needs() {
            Needs::Input(_) => input(sim),
            Needs::Nothing | Needs::All => TickInput::default(),
            Needs::Finished(_) => break,
        };
        let mut out = Vec::new();
        sim.tick(i, &mut out);
        sim.check_cells().expect("INV-4");
        sim.check_actors().expect("INV-5");
        let stop = done(sim, &out);
        all.extend(out);
        if stop {
            break;
        }
    }
    all
}

fn cast(slot: u8, power: u8, aim: u16) -> TickInput {
    act(Act::Cast { slot, power }, aim)
}

fn to_action(sim: &mut Sim) {
    run(
        sim,
        600,
        |_| TickInput::default(),
        |s, _| s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(sim.turn().phase, TurnPhase::Action);
}

fn wiz(sim: &Sim, id: u8) -> sim::ArtificerView {
    sim.artificers()[usize::from(id)]
}

fn settle(sim: &mut Sim) {
    // Lets artificers land during TurnIntro.
    to_action(sim);
    assert!(wiz(sim, 0).grounded, "wizard 0 landed");
}

#[test]
fn turn_order_starts_at_first_seat() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 120));
    let t = sim.turn();
    assert_eq!(t.phase, TurnPhase::TurnIntro);
    assert_eq!(t.active_seat, Some(sim::first_seat(SEED, 2)));
    assert_eq!(sim.needs(), Needs::Nothing);
    let ev = run(&mut sim, 1, |_| TickInput::default(), |_, _| false);
    assert!(ev.contains(&SimEvent::TurnBegan {
        seat: SeatId(0),
        artificer: ArtificerId(0)
    }));
    to_action(&mut sim);
    assert_eq!(sim.turn().ticks_in_phase, 0);
    assert_eq!(sim.needs(), Needs::Input(SeatId(0)));
}

#[test]
fn walk_off_a_ledge_takes_fall_damage() {
    let mut lv = level(vec![(120, 149), (400, 286)]);
    set(&mut lv, 100, 150, 140, 160, STONE);
    let mut sim = duel(lv, config(120, 1200));
    settle(&mut sim);
    let y0 = wiz(&sim, 0).pos.y;
    let ev = run(
        &mut sim,
        600,
        |_| press(buttons::RIGHT),
        |s, _| wiz(s, 0).grounded && wiz(s, 0).pos.y > 200,
    );
    let w = wiz(&sim, 0);
    assert!(w.pos.y - y0 > 70, "fell {} px", w.pos.y - y0);
    // 137 px drop: 8 + 67 / 5 = 21, capped at 20 (CD §1.2: 8–20 HP).
    assert!(ev.contains(&SimEvent::Damage {
        artificer: ArtificerId(0),
        amount: 20,
        kind: DamageKind::Impact,
        at: w.pos,
        cause: DamageCause::Fall,
        by: None,
    }));
    assert_eq!(w.hp, 100);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Footstep { mat, .. } if *mat == STONE))
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Landed { mat, .. } if *mat == BEDROCK))
    );
}

#[test]
fn short_drops_do_not_hurt_and_bumps_are_climbed() {
    let mut lv = level(vec![(100, 286), (400, 286)]);
    // A 3 px bump, then a 4 px wall the artificer cannot auto-step.
    set(&mut lv, 110, 284, 130, 286, STONE);
    set(&mut lv, 160, 280, 170, 286, STONE);
    let mut sim = duel(lv, config(120, 1200));
    settle(&mut sim);
    run(&mut sim, 200, |_| press(buttons::RIGHT), |_, _| false);
    let w = wiz(&sim, 0);
    assert_eq!(w.hp, 120, "no damage from 3 px steps");
    // Stopped against the 7 px wall at x = 160: hitbox right edge at 159.
    assert_eq!(w.pos.x, 160 - 4);
    assert!(w.grounded);
}

#[test]
fn hover_gauge_depletes_and_refills_next_turn() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 300));
    settle(&mut sim);
    let y0 = wiz(&sim, 0).pos.y;
    let mut hovering = 0;
    let ev = run(
        &mut sim,
        300,
        |_| press(buttons::HOVER),
        |s, _| {
            hovering += s.stats().hover.count;
            wiz(s, 0).hover == 0
        },
    );
    let w = wiz(&sim, 0);
    assert_eq!(w.hover, 0);
    assert!(y0 - w.pos.y > 40, "rose {} px", y0 - w.pos.y);
    assert!(
        (100..=130).contains(&hovering),
        "{hovering} ticks of thrust"
    );
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Damage { .. })));
    // Pass; seat 1's turn times out; seat 0's next intro refills the gauge.
    run(&mut sim, 1, |_| act(Act::EndTurn, 0), |_, _| true);
    run(
        &mut sim,
        2000,
        |_| TickInput::default(),
        |s, _| s.turn().turn == 2,
    );
    assert_eq!(sim.turn().active_seat, Some(SeatId(0)));
    assert_eq!(sim.turn().round, 2);
    assert_eq!(wiz(&sim, 0).hover, 100);
    // Fuel ran out at the apex, well over 70 px up: the fall from there hurts (8–20 HP).
    assert_eq!(wiz(&sim, 0).hp, 100);
}

#[test]
fn retreat_gives_panic_sprint_and_a_hover_burst() {
    let mut sim = duel(level(vec![(100, 286), (450, 286)]), config(120, 1200));
    settle(&mut sim);
    // Drain the gauge on the spot, then land.
    run(
        &mut sim,
        300,
        |_| press(buttons::HOVER),
        |s, _| wiz(s, 0).hover == 0,
    );
    run(
        &mut sim,
        300,
        |_| TickInput::default(),
        |s, _| wiz(s, 0).grounded,
    );
    let x0 = wiz(&sim, 0).pos.x;
    run(&mut sim, 40, |_| press(buttons::RIGHT), |_, _| false);
    let action_px = wiz(&sim, 0).pos.x - x0;
    // Cast a spark bolt straight up: Action → Retreat.
    let ev = run(
        &mut sim,
        1,
        |_| {
            act(
                Act::Cast {
                    slot: 1,
                    power: 100,
                },
                0x4000,
            )
        },
        |_, _| true,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::PhaseChanged {
            phase: TurnPhase::Retreat,
            ..
        }
    )));
    assert_eq!(wiz(&sim, 0).hover, 30, "+30 burst on an empty gauge");
    let x1 = wiz(&sim, 0).pos.x;
    run(&mut sim, 40, |_| press(buttons::RIGHT), |_, _| false);
    let retreat_px = wiz(&sim, 0).pos.x - x1;
    assert_eq!(action_px, 40);
    assert_eq!(retreat_px, 50, "+25 % walk speed");
    // Casting again in Retreat is refused.
    let ev = run(
        &mut sim,
        1,
        |_| act(Act::Cast { slot: 1, power: 50 }, 0),
        |_, _| true,
    );
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::CannotCast
    }));
}

#[test]
fn timer_expiry_resolves_and_cooldowns_tick() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 60));
    settle(&mut sim);
    // Turn 1: a 7-point heavy bomb thrown far away sets cooldown 2.
    run(&mut sim, 1, |_| cast(2, 100, 0x2000), |_, _| true);
    assert_eq!(
        wiz(&sim, 0).cooldowns,
        [0, 0, 2, 0, 0, 0, 0],
        "Weight 7 waits two turns. Light recipes on 6 and 7 start ready."
    );
    // Seat 1 times out; seat 0's Action on round 2 still has spell 2 on cooldown 2.
    run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(0)) && s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(sim.turn().round, 2);
    assert_eq!(wiz(&sim, 0).cooldowns, [0, 0, 2, 0, 0, 0, 0]);
    let ev = run(&mut sim, 1, |_| cast(2, 100, 0x2000), |_, _| true);
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::OnCooldown { turns: 2 }
    }));
    // Seat 0's Action times out: straight to TurnResolve (no Retreat/Chaos), cooldown ticks 2 -> 1.
    let ev = run(
        &mut sim,
        100,
        |_| TickInput::default(),
        |s, _| s.turn().phase == TurnPhase::TurnResolve,
    );
    let phases: Vec<TurnPhase> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::PhaseChanged { phase, .. } => Some(*phase),
            _ => None,
        })
        .collect();
    assert_eq!(phases, [TurnPhase::TurnResolve], "no Retreat or Chaos");
    assert_eq!(sim.turn().ticks_in_phase, 0);
    // Round 3: spell 2 is at cooldown 1 (rejected), while 0-CD spell 1 casts freely.
    run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(0)) && s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(wiz(&sim, 0).cooldowns, [0, 0, 1, 0, 0, 0, 0]);
    let ev = run(&mut sim, 1, |_| cast(2, 100, 0x2000), |_, _| true);
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::OnCooldown { turns: 1 }
    }));
    let ev = run(&mut sim, 1, |_| cast(1, 100, 0x4000), |_, _| true);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 1, .. }))
    );
    // Round 4: spell 2 is ready again (cooldown 0).
    run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(0)) && s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(wiz(&sim, 0).cooldowns, [0, 0, 0, 0, 0, 0, 0]);
    let ev = run(&mut sim, 1, |_| cast(2, 100, 0x2000), |_, _| true);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 2, .. }))
    );
    assert_eq!(wiz(&sim, 0).cooldowns, [0, 0, 2, 0, 0, 0, 0]);
}

fn phases(ev: &[SimEvent]) -> Vec<TurnPhase> {
    ev.iter()
        .filter_map(|e| match e {
            SimEvent::PhaseChanged { phase, .. } => Some(*phase),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bomb_kills_an_artificer_and_the_match_is_won() {
    // Seat 1 stands 40 px to the right; a flat full-power lob hits it directly.
    let mut sim = duel(level(vec![(100, 286), (140, 286)]), config(20, 1200));
    settle(&mut sim);
    let ev = run(&mut sim, 1, |_| cast(0, 100, 0), |_, _| true);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::BodySpawned { .. })));
    assert_eq!(sim.bodies().len(), 1);
    let ev = run(&mut sim, 2000, |_| TickInput::default(), |_, _| false);
    assert!(ev.contains(&SimEvent::Damage {
        artificer: ArtificerId(1),
        amount: 24,
        kind: DamageKind::Impact,
        at: sim::Px { x: 140, y: 280 },
        cause: DamageCause::Hit,
        by: Some(SeatId(0)),
    }));
    // The bomb's blast is credited to its caster too (P2b attribution).
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Damage {
            artificer: ArtificerId(1),
            cause: DamageCause::Blast,
            by: Some(SeatId(0)),
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Explosion { .. })));
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Knockout {
            artificer: ArtificerId(1),
            ..
        }
    )));
    assert_eq!(
        phases(&ev),
        [TurnPhase::TurnResolve],
        "a deciding hit during retreat goes directly to resolution"
    );
    assert!(ev.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(0))
    }));
    assert_eq!(sim.needs(), Needs::Finished(Outcome::Win(TeamId(0))));
    assert_eq!(wiz(&sim, 0).hp, 20, "the caster was out of reach");
    assert!(!wiz(&sim, 1).alive);
    // Finished: ticks are no-ops.
    let (t, h) = (sim.tick_count(), sim.state_hash());
    sim.tick(TickInput::default(), &mut Vec::new());
    assert_eq!((sim.tick_count(), sim.state_hash()), (t, h));
}

#[test]
fn chaos_ends_on_quiescence_after_its_minimum() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 1200));
    settle(&mut sim);
    // Spark bolt into the floor right in front: everything is quiet long before the cap.
    run(&mut sim, 1, |_| cast(1, 100, 0xE000), |_, _| true);
    run(
        &mut sim,
        400,
        |_| TickInput::default(),
        |s, _| s.turn().phase == TurnPhase::Chaos,
    );
    let mut chaos_ticks = 0u32;
    run(
        &mut sim,
        600,
        |_| TickInput::default(),
        |s, _| {
            chaos_ticks += 1;
            s.turn().phase == TurnPhase::TurnResolve
        },
    );
    // Default chaos_min 90, cap 480: quiet well before the cap.
    assert!(
        (90..200).contains(&chaos_ticks),
        "{chaos_ticks} ticks of Chaos"
    );
    assert_eq!(sim.turn().phase, TurnPhase::TurnResolve);
    assert!(sim.bodies().is_empty());
}

#[test]
fn explosions_hurt_and_launch_artificers() {
    let mut sim = sandbox(level(vec![(100, 286)]));
    run(&mut sim, 30, |_| TickInput::default(), |_, _| false);
    assert!(wiz(&sim, 0).grounded);
    // A bomb straight down at the caster's feet.
    let ev = run(
        &mut sim,
        30,
        |_| cast(0, 100, 0xC000),
        |s, _| s.bodies().is_empty(),
    );
    let ev2 = run(&mut sim, 2, |_| TickInput::default(), |_, _| false);
    let all: Vec<SimEvent> = ev.into_iter().chain(ev2).collect();
    assert!(all.iter().any(|e| matches!(
        e,
        SimEvent::Damage {
            artificer: ArtificerId(0),
            kind: DamageKind::Blast,
            ..
        }
    )));
    assert!(wiz(&sim, 0).vy < 0 || !wiz(&sim, 0).grounded, "launched");
    assert!(wiz(&sim, 0).hp < 120);
}

fn sandbox(level: Level) -> Sim {
    let init = MatchInit {
        seed: SEED,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            ..config(120, 1200)
        },
        level,
        seats: vec![SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: book(),
            tombstone: TombstoneMask::SOLID,
        }],
    };
    Sim::new(tables(), &init).expect("valid init")
}

#[test]
fn ring_out_is_instant_and_wins() {
    // Seat 1 spawns over a hole in the floor.
    let mut lv = level(vec![(100, 286), (400, 286)]);
    set(&mut lv, 380, 287, 420, 287, MatId::AIR);
    let mut sim = duel(lv, config(120, 120));
    let ev = run(
        &mut sim,
        200,
        |_| TickInput::default(),
        |s, _| !wiz(s, 1).alive,
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::RingOut {
            artificer: ArtificerId(1),
            ..
        }
    )));
    assert_eq!(wiz(&sim, 1).hp, 0);
    let ev = run(&mut sim, 2000, |_| TickInput::default(), |_, _| false);
    assert!(ev.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(0))
    }));
}

#[test]
fn remove_seat_mid_turn_ends_the_turn_and_the_match() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 1200));
    settle(&mut sim);
    run(&mut sim, 10, |_| press(buttons::RIGHT), |_, _| false);
    sim.remove_seat(SeatId(0));
    sim.remove_seat(SeatId(9)); // out of range: ignored
    assert_eq!(sim.needs(), Needs::Nothing);
    let ev = run(&mut sim, 1, |_| TickInput::default(), |_, _| true);
    assert_eq!(phases(&ev), [TurnPhase::TurnResolve]);
    let ev = run(&mut sim, 200, |_| TickInput::default(), |_, _| false);
    assert!(ev.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(1))
    }));
    assert!(!wiz(&sim, 0).alive);
}

#[test]
fn remove_seat_at_any_tick_is_legal() {
    // Removing the inactive seat during Chaos: the turn finishes, then seat 0 wins.
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 1200));
    settle(&mut sim);
    run(&mut sim, 1, |_| cast(1, 100, 0x4000), |_, _| true);
    run(
        &mut sim,
        400,
        |_| TickInput::default(),
        |s, _| s.turn().phase == TurnPhase::Chaos,
    );
    sim.remove_seat(SeatId(1));
    let ev = run(&mut sim, 2000, |_| TickInput::default(), |_, _| false);
    assert!(ev.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(0))
    }));
}

#[test]
fn conceding_while_not_active_ends_the_opponents_action() {
    // Unlimited Action: without the rule the result would wait forever.
    let mut cfg = config(120, 1200);
    cfg.phase_ticks.action = None;
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), cfg);
    settle(&mut sim);
    assert_eq!(sim.needs(), Needs::Input(SeatId(0)));
    sim.remove_seat(SeatId(1));
    assert_eq!(sim.needs(), Needs::Nothing);
    let ev = run(&mut sim, 200, |_| TickInput::default(), |_, _| false);
    assert_eq!(phases(&ev), [TurnPhase::TurnResolve]);
    assert!(ev.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(0))
    }));
}

fn paint(sim: &mut Sim, op: SandboxOp) -> Vec<SimEvent> {
    run(sim, 1, |_| act(Act::Sandbox(op), 0), |_, _| true)
}

/// A stroke paints exactly the cells within its radius of the line through its points.
#[test]
fn a_paint_stroke_covers_its_line_and_nothing_else() {
    let base = sandbox(Level::flat(512, 288));
    for (pts, radius) in [
        (&[(40, 40), (200, 90), (120, 150), (120, 60)][..], 4u8),
        (&[(300, 20), (20, 200)][..], 0),
        (&[(0, 0), (30, 3)][..], 16),
        (&[(77, 88)][..], 7),
    ] {
        let mut sim = base.clone();
        let stroke = Stroke::from_slice(pts).unwrap();
        paint(
            &mut sim,
            SandboxOp::PaintStroke {
                stroke,
                mat: STONE,
                radius,
            },
        );
        for y in 0..288i32 {
            for x in 0..512i32 {
                // Within the radius of any segment, the plain way: squared, and times the
                // segment's squared length twice over to stay in whole numbers.
                let covered = (0..pts.len().max(2) - 1).any(|k| {
                    let f = |(x, y): (u16, u16)| (i64::from(x), i64::from(y));
                    let (a, b) = (f(pts[k]), f(pts[(k + 1).min(pts.len() - 1)]));
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let (px, py) = (i64::from(x) - a.0, i64::from(y) - a.1);
                    let l = (dx * dx + dy * dy).max(1);
                    let t = (px * dx + py * dy).clamp(0, l);
                    let (qx, qy) = (px * l - t * dx, py * l - t * dy);
                    let r = i64::from(radius) * l;
                    qx * qx + qy * qy <= r * r
                });
                let painted = sim.cells()[(y * 512 + x) as usize].mat == STONE;
                assert_eq!(painted, covered, "({x}, {y}) of {pts:?}, radius {radius}");
            }
        }
    }
}

/// One point is the same dab as before, cell for cell and tick for tick.
#[test]
fn a_stroke_of_one_point_is_a_dab() {
    let mut a = sandbox(level(vec![(100, 286)]));
    let mut b = a.clone();
    let stroke = Stroke::from_slice(&[(100, 270)]).unwrap();
    let (x, y, mat, radius) = (100, 270, WATER, 9);
    paint(&mut a, SandboxOp::Paint { x, y, mat, radius });
    paint(
        &mut b,
        SandboxOp::PaintStroke {
            stroke,
            mat,
            radius,
        },
    );
    for _ in 0..60 {
        assert_eq!(a.state_hash(), b.state_hash());
        for sim in [&mut a, &mut b] {
            run(sim, 1, |_| TickInput::default(), |_, _| true);
        }
    }
}

/// It comes from the network: anything out of bounds is refused and changes nothing.
#[test]
fn a_bad_paint_stroke_is_refused() {
    let stroke = |pts: &[(u16, u16)]| Stroke::from_slice(pts).unwrap();
    let good = stroke(&[(10, 10), (60, 10)]);
    let with_n = |n| Stroke { n, ..good };
    let zigzag: Vec<_> = (0..16).map(|k| (100 + 40 * (k % 2), 100)).collect();
    let bad = [
        (with_n(0), WATER, 4),
        (with_n(17), WATER, 4),
        (with_n(255), WATER, 4),
        (good, WATER, 17),
        (good, MatId(250), 4),
        (stroke(&[(10, 10), (512, 10)]), WATER, 4),
        (stroke(&[(u16::MAX, u16::MAX)]), WATER, 4),
        (stroke(&zigzag), WATER, 4),
    ];
    let base = sandbox(Level::flat(512, 288));
    for (stroke, mat, radius) in bad {
        let mut sim = base.clone();
        let ev = paint(
            &mut sim,
            SandboxOp::PaintStroke {
                stroke,
                mat,
                radius,
            },
        );
        let reason = RejectReason::BadTarget;
        let seat = SeatId(0);
        assert!(
            ev.contains(&SimEvent::InputRejected { seat, reason }),
            "{stroke:?} {mat:?} {radius}"
        );
        assert!(sim.cells().iter().all(|c| c.mat != WATER));
    }
    // Not in a real match.
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 1200));
    settle(&mut sim);
    let op = SandboxOp::PaintStroke {
        stroke: good,
        mat: WATER,
        radius: 4,
    };
    let reason = RejectReason::NotSandbox;
    let seat = SeatId(0);
    assert!(paint(&mut sim, op).contains(&SimEvent::InputRejected { seat, reason }));
}

#[test]
fn sandbox_tools_work_only_in_sandbox() {
    let mut sim = duel(level(vec![(100, 286), (400, 286)]), config(120, 1200));
    settle(&mut sim);
    let ev = run(
        &mut sim,
        1,
        |_| act(Act::Sandbox(SandboxOp::NoCooldowns(true)), 0),
        |_, _| true,
    );
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::NotSandbox
    }));

    let mut sim = sandbox(level(vec![(100, 286)]));
    assert_eq!(sim.turn().phase, TurnPhase::Sandbox);
    let ops = [
        SandboxOp::NoCooldowns(true),
        SandboxOp::SpawnDummy { x: 200, y: 286 },
        SandboxOp::Paint {
            x: 100,
            y: 280,
            mat: WATER,
            radius: 6,
        },
        SandboxOp::Paint {
            x: 600,
            y: 0,
            mat: WATER,
            radius: 1,
        },
    ];
    let mut k = 0;
    let ev = run(
        &mut sim,
        4,
        |_| {
            k += 1;
            act(Act::Sandbox(ops[k - 1]), 0)
        },
        |_, _| false,
    );
    assert_eq!(sim.artificers().len(), 2);
    assert_eq!(sim.artificers()[1].seat, None);
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::BadTarget
    }));
    // Standing in painted water stains the artificer Wet.
    run(&mut sim, 20, |_| TickInput::default(), |_, _| false);
    assert!(wiz(&sim, 0).stains[StatusKind::Wet as usize] > 0);
    // No cooldowns: casts set no cooldown; the sandbox never leaves its phase.
    for _ in 0..5 {
        run(&mut sim, 1, |_| cast(2, 100, 0x4000), |_, _| true);
    }
    assert_eq!(wiz(&sim, 0).cooldowns, [0; 7]);
    assert_eq!(sim.turn().phase, TurnPhase::Sandbox);
    // Hand control to the dummy and walk it.
    run(
        &mut sim,
        1,
        |_| {
            act(
                Act::Sandbox(SandboxOp::Control {
                    artificer: ArtificerId(1),
                }),
                0,
            )
        },
        |_, _| true,
    );
    let x = wiz(&sim, 1).pos.x;
    run(&mut sim, 20, |_| press(buttons::LEFT), |_, _| false);
    assert!(wiz(&sim, 1).pos.x < x);
}

/// INV-1 and INV-3 with artificers walking and a bomb in flight.
#[test]
fn replay_and_snapshot_with_actors() {
    let script = |s: &Sim| -> TickInput {
        let t = s.turn();
        match (t.phase, t.ticks_in_phase) {
            (TurnPhase::Action, 30) => cast(0, 80, 0x2800),
            (TurnPhase::Action, _) => {
                press(buttons::RIGHT | (buttons::HOVER * u8::from(t.turn % 2 == 1)))
            }
            (_, _) => press(buttons::LEFT),
        }
    };
    let play = |n: u32| {
        let mut sim = duel(level(vec![(100, 286), (300, 286)]), config(120, 300));
        let mut hashes = Vec::new();
        for _ in 0..n {
            let i = match sim.needs() {
                Needs::Input(_) => script(&sim),
                _ => TickInput::default(),
            };
            sim.tick(i, &mut Vec::new());
            hashes.push(sim.state_hash());
        }
        (sim, hashes)
    };
    let (_, a) = play(900);
    let (_, b) = play(900);
    assert_eq!(a, b, "INV-1");

    let (mut sim, _) = play(0);
    run(&mut sim, 2000, script, |s, _| !s.bodies().is_empty());
    assert!(!sim.bodies().is_empty(), "a bomb is in flight");
    let mut restored = Sim::restore(sim.tables().clone(), &sim.snapshot()).expect("restores");
    assert_eq!(restored.state_hash(), sim.state_hash(), "INV-3");
    for _ in 0..600 {
        let i = match sim.needs() {
            Needs::Input(_) => script(&sim),
            _ => TickInput::default(),
        };
        sim.tick(i, &mut Vec::new());
        restored.tick(i, &mut Vec::new());
        assert_eq!(restored.state_hash(), sim.state_hash());
    }
}

/// INV-9 in miniature: arbitrary inputs (bad spells, powers, sandbox ops outside the sandbox,
/// every button) never panic and keep INV-4/5/6.
#[test]
fn arbitrary_inputs_never_panic() {
    for seed in 0..4u64 {
        let mut lv = level(vec![(100, 286), (300, 286), (200, 286), (400, 286)]);
        set(&mut lv, 150, 200, 350, 210, STONE);
        let seat = |team| SeatInit {
            team: TeamId(team),
            artificers: 1,
            spellbook: book(),
            tombstone: TombstoneMask::SOLID,
        };
        let init = MatchInit {
            seed,
            config: config(60, 200),
            level: lv,
            seats: vec![seat(0), seat(1), seat(2), seat(0)],
        };
        let mut sim = Sim::new(tables(), &init).expect("valid");
        let mut t = 0u32;
        run(
            &mut sim,
            6000,
            |_| {
                t += 1;
                let r = sim::rng::rng(seed, t, 0, 0, 9);
                let act = match r >> 28 {
                    0 => Some(Act::Cast {
                        slot: (r & 7) as u8,
                        power: (r >> 8) as u8,
                    }),
                    1 => Some(Act::Swift { power: 50 }),
                    2 => Some(Act::EndTurn),
                    3 => Some(Act::Sandbox(SandboxOp::Paint {
                        x: 10,
                        y: 10,
                        mat: WATER,
                        radius: 3,
                    })),
                    _ => None,
                };
                TickInput {
                    buttons: (r >> 3) as u8,
                    aim: (r >> 12) as u16,
                    act,
                }
            },
            |_, _| false,
        );
        if seed == 1 {
            sim.remove_seat(SeatId(2));
        }
    }
}

/// INV-6 (A4, E1 finding): a artificer in a pocket under an overhang with a crust setting through
/// its hitbox (drowned_apothecary: the lava tide under a drain pipe, lava + water → stone).
/// Lifting straight up hits the overhang; it steps out sideways (towards the map centre).
#[test]
fn buried_under_an_overhang_steps_out_sideways() {
    let mut lv = level(vec![(100, 286)]);
    // Hitbox x 96..=103, y 272..=285. Overhang 5 px above the head, crust through the waist,
    // both centred on the artificer so either side is 16 px away; inwards (right) wins the tie.
    set(&mut lv, 88, 240, 111, 266, STONE);
    set(&mut lv, 88, 278, 111, 278, STONE);
    let mut sim = sandbox(lv);
    run(&mut sim, 120, |_| TickInput::default(), |_, _| false);
    let w = wiz(&sim, 0);
    assert!(w.alive);
    assert_eq!(w.pos.x, 116, "stepped 16 px right, inwards: {:?}", w.pos);
    assert!(w.grounded, "landed: {:?}", w.pos);
}

/// INV-6 fallback: encased deeper than the unstick reach, the artificer rises through the rock
/// (`UNSTICK_PX` a tick) and stands on top within the INV-6 window.
#[test]
fn encased_artificer_rises_out_of_the_rock() {
    let mut lv = level(vec![(100, 286)]);
    set(&mut lv, 40, 230, 160, 286, STONE);
    let mut sim = sandbox(lv);
    run(&mut sim, 120, |_| TickInput::default(), |_, _| false);
    let w = wiz(&sim, 0);
    assert!(w.alive);
    assert_eq!(w.pos.y + 7, 230, "standing on the block: {:?}", w.pos);
    assert!(w.grounded);
}

// ------------------------------------------------------------------------ map edges (QA1 F4)

/// Neon's ruling on F4: the left and right edges are walls for artificers, the same on both sides.
#[test]
fn side_edges_are_walls_for_artificers() {
    for (feet, dir, wall_x) in [(12, buttons::LEFT, 4), (500, buttons::RIGHT, 508)] {
        let mut sim = sandbox(level(vec![(feet, 286)]));
        let ev = run(&mut sim, 300, |_| press(dir), |_, _| false);
        let w = wiz(&sim, 0);
        assert!(w.alive, "walked into the {dir} edge and lived");
        assert_eq!(w.pos.x, wall_x, "stopped flush against the edge");
        assert!(!ev.iter().any(|e| matches!(e, SimEvent::RingOut { .. })));
        // Hovering into it does not get past it either.
        run(&mut sim, 200, |_| press(dir | buttons::HOVER), |_, _| false);
        assert_eq!(wiz(&sim, 0).pos.x, wall_x);
    }
}

/// Knockback into a side edge stops there (slam damage at extreme speed, as against any wall).
#[test]
fn a_blast_cannot_push_an_artificer_out_through_a_side() {
    // A dummy 2 px from the right edge takes a flat full-power bomb from 40 px away.
    let mut sim = sandbox(level(vec![(466, 286)]));
    run(
        &mut sim,
        1,
        |_| act(Act::Sandbox(SandboxOp::SpawnDummy { x: 506, y: 286 }), 0),
        |_, _| true,
    );
    run(&mut sim, 30, |_| TickInput::default(), |_, _| false);
    let ev = run(&mut sim, 1, |_| cast(0, 100, 0), |_, _| true);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::BodySpawned { .. })));
    let mut max_x = 0;
    let ev = run(
        &mut sim,
        300,
        |_| TickInput::default(),
        |s, _| {
            max_x = max_x.max(wiz(s, 1).pos.x);
            false
        },
    );
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::Damage {
                artificer: ArtificerId(1),
                ..
            }
        )),
        "the bomb hit the dummy"
    );
    assert!(wiz(&sim, 1).alive, "no side ring-out");
    assert_eq!(
        max_x, 508,
        "pinned flush against the right edge, never past it"
    );
}

/// With no footing at the side edge the artificer still falls into the bottom abyss.
#[test]
fn off_the_floor_at_a_side_edge_falls_into_the_abyss() {
    let mut lv = level(vec![(40, 286)]);
    set(&mut lv, 0, 287, 20, 287, MatId::AIR);
    let mut sim = sandbox(lv);
    let ev = run(
        &mut sim,
        600,
        |_| press(buttons::LEFT),
        |s, _| !wiz(s, 0).alive,
    );
    let at = ev.iter().find_map(|e| match e {
        SimEvent::RingOut { at, .. } => Some(*at),
        _ => None,
    });
    let at = at.expect("rang out");
    assert!(at.y >= i32::from(H), "through the bottom: {at:?}");
    assert!(
        (0..i32::from(W)).contains(&at.x),
        "inside the side edges: {at:?}"
    );
}

/// Hovering never takes a artificer above the top edge.
#[test]
fn hover_stops_at_the_top_edge() {
    let mut lv = level(vec![(100, 29)]);
    set(&mut lv, 90, 30, 110, 30, STONE);
    let mut sim = sandbox(lv);
    run(&mut sim, 30, |_| TickInput::default(), |_, _| false);
    let mut top = i32::MAX;
    run(
        &mut sim,
        240,
        |_| press(buttons::HOVER),
        |s, _| {
            top = top.min(wiz(s, 0).pos.y - 7);
            false
        },
    );
    assert_eq!(top, 0, "reached the top edge and no further");
}

/// Projectiles leave through the side edges (despawn, no impact); the sky stays open to them.
#[test]
fn projectiles_despawn_off_the_side_edges() {
    let mut sim = sandbox(level(vec![(16, 286)]));
    run(&mut sim, 30, |_| TickInput::default(), |_, _| false);
    // Spell 1: spark bolt, flat to the left.
    let ev = run(&mut sim, 1, |_| cast(1, 100, 32768), |_, _| true);
    assert!(ev.iter().any(|e| matches!(e, SimEvent::BodySpawned { .. })));
    let ev = run(&mut sim, 60, |_| TickInput::default(), |_, _| false);
    assert!(sim.bodies().is_empty(), "the bolt left the map");
    assert!(!ev.iter().any(|e| matches!(e, SimEvent::Impact { .. })));
}

/// QA2 N2: a artificer whose own turn-start Burning tick takes it to 0 HP is knocked out before
/// the turn is handed to it: no `Input` is ever asked of its seat, and with one team left the
/// match is won at once (it used to get an Action phase at 0 HP and the match ended only after
/// that turn).
#[test]
fn a_turn_start_status_ko_is_resolved_before_the_turn_is_handed_over() {
    let mut t = (*tables()).clone();
    t.statuses = vec![sim::tables::StatusProps {
        kind: StatusKind::Burning,
        threshold: 40,
        duration_turns: 2,
        modifiers: vec![sim::tables::StatusMod::StartOfTurnDamage(10)],
    }];
    // Let Water apply a Burning stain (no contact damage) so seat 0 arrives at 10 HP with
    // Burning active, ready to be KO'd by the start-of-turn Burn tick on its next turn.
    t.materials[usize::from(WATER.0)].stain = Some(StainProps {
        kind: StatusKind::Burning,
        rate: 100,
    });
    let mut lvl = level(vec![(100, 286), (400, 286)]);
    // A small puddle just to the right of seat 0.
    for x in 108..116usize {
        lvl.cells[285 * usize::from(lvl.w) + x] = WATER;
    }
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: config(10, 60),
        level: lvl,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(Arc::new(t), &init).expect("valid init");
    settle(&mut sim);
    // Walk right into the puddle to gain Burning stain, then pass.
    run(
        &mut sim,
        20,
        |_| press(buttons::RIGHT),
        |s, _| wiz(s, 0).stains[StatusKind::Burning as usize] == 100,
    );
    assert_eq!(wiz(&sim, 0).hp, 10);
    assert_eq!(wiz(&sim, 0).stains[StatusKind::Burning as usize], 100);
    run(&mut sim, 1, |_| act(Act::EndTurn, 0), |_, _| true);
    // Seat 1 times out; seat 0's turn starts with a 10 Burn tick: KO, and team 1 has won.
    let stained_turn = sim.turn().turn;
    let mut asked_dead_seat = false;
    let ev = run(
        &mut sim,
        5000,
        |s| {
            asked_dead_seat |=
                s.turn().active_seat == Some(SeatId(0)) && s.turn().turn > stained_turn;
            TickInput::default()
        },
        |_, _| false,
    );
    assert!(!asked_dead_seat, "the KO'd wizard's seat was asked to act");
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Damage {
            artificer: ArtificerId(0),
            amount: 10,
            kind: DamageKind::Burn,
            cause: DamageCause::Status { .. },
            by: None,
            ..
        }
    )));
    let ko = ev
        .iter()
        .position(|e| {
            matches!(
                e,
                SimEvent::Knockout {
                    artificer: ArtificerId(0),
                    ..
                }
            )
        })
        .expect("knocked out");
    let won = ev
        .iter()
        .position(|e| {
            *e == SimEvent::MatchEnded {
                outcome: Outcome::Win(TeamId(1)),
            }
        })
        .expect("team 1 wins");
    assert!(ko < won);
    assert!(
        !ev[ko..].iter().any(|e| matches!(
            e,
            SimEvent::TurnBegan { .. } | SimEvent::PhaseChanged { .. }
        )),
        "nothing more happens after the KO: {:?}",
        &ev[ko..]
    );
    assert_eq!(sim.needs(), Needs::Finished(Outcome::Win(TeamId(1))));
}

/// P3b (Neon's F6/N4 ruling): contact damage from a material with a `turn_cap` stops at the cap
/// for the rest of the turn and starts again at the next turn start; uncapped contact damage
/// (Lava) is not limited.
#[test]
fn capped_contact_damage_stops_at_the_cap_each_turn() {
    const HOT: MatId = MatId(1); // Bedrock, made a capped 6 HP/s hot plate
    const LAVA: MatId = MatId(2); // Stone, an uncapped 6 HP/s one
    let mut t = (*tables()).clone();
    t.materials[usize::from(HOT.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 6,
        kind: DamageKind::Burn,
        turn_cap: Some(20),
    });
    t.materials[usize::from(LAVA.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 6,
        kind: DamageKind::Burn,
        turn_cap: None,
    });
    let mut lv = level(vec![(100, 286), (400, 286)]);
    // Artificer 1 stands on uncapped Stone instead of the (capped) bedrock floor.
    set(&mut lv, 380, 287, 420, 287, LAVA);
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: config(120, 300),
        level: lv,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(Arc::new(t), &init).expect("valid init");
    // Seat 0's whole turn (5 s Action, timed out; 20 HP takes 3.3 s): capped at 20; the
    // uncapped one keeps going.
    run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(1)),
    );
    assert_eq!(wiz(&sim, 0).hp, 100, "capped at 20 for the turn");
    assert!(wiz(&sim, 1).hp < 120 - 25, "uncapped: {}", wiz(&sim, 1).hp);
    // A new turn resets the counter: another 20, then nothing more.
    run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(0)),
    );
    assert!(wiz(&sim, 1).alive);
    assert_eq!(wiz(&sim, 0).hp, 80, "20 more in seat 1's turn");
}

/// SIM 37: everything a player stands in, and Burning as their turn begins, takes at most
/// `LINGER_LIMIT` from them until their own turn has ended, however many rivals play first, and a save partway remembers what it took.
/// In a Live Trial there is no such limit.
#[test]
fn lingering_damage_is_limited_until_your_own_turn_ends() {
    const HOT: MatId = MatId(2); // Stone, burning at 60 a second
    let mut t = (*tables()).clone();
    t.materials[usize::from(HOT.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 60,
        kind: DamageKind::Burn,
        turn_cap: None,
    });
    // It also sets them Burning, which hurts again as their own turn begins.
    t.materials[usize::from(HOT.0)].stain = Some(StainProps {
        kind: StatusKind::Burning,
        rate: 25,
    });
    t.statuses = vec![sim::tables::StatusProps {
        kind: StatusKind::Burning,
        threshold: 40,
        duration_turns: 2,
        modifiers: vec![sim::tables::StatusMod::StartOfTurnDamage(10)],
    }];
    let t = Arc::new(t);
    let mut lv = level(vec![(60, 286), (180, 286), (300, 286), (440, 286)]);
    set(&mut lv, 420, 287, 460, 287, HOT);
    let init = |mode| MatchInit {
        seed: SEED,
        config: MatchConfig {
            mode,
            ..config(500, 300)
        },
        level: lv.clone(),
        seats: (0..4)
            .map(|team| SeatInit {
                team: TeamId(team),
                artificers: 1,
                spellbook: book(),
                tombstone: TombstoneMask::SOLID,
            })
            .collect(),
    };
    let limit = sim::LINGER_LIMIT;
    let mut sim = Sim::new(t.clone(), &init(sim::MatchMode::FreeForAll)).expect("valid init");
    let lost = |s: &Sim| 500 - wiz(s, 3).hp;
    let pass = |_: &Sim| TickInput::default();
    // Partway through the first rival's turn, save and carry on from the copy.
    run(&mut sim, 60, pass, |_, _| false);
    assert!((30..limit).contains(&lost(&sim)), "{}", lost(&sim));
    let mut saved = Sim::restore(t.clone(), &sim.snapshot()).expect("a good save");
    // Three rivals' turns and the player's own: one limit for all of it.
    for s in [&mut sim, &mut saved] {
        run(s, 9000, pass, |s, _| {
            s.turn().active_seat == Some(SeatId(3))
        });
        assert_eq!(lost(s), limit, "after three rivals");
        run(s, 9000, pass, |s, _| {
            s.turn().active_seat != Some(SeatId(3))
        });
        assert_eq!(lost(s), limit, "through their own turn");
        // Then it starts again.
        run(s, 90, pass, |_, _| false);
        assert!(lost(s) > limit);
        run(s, 9000, pass, |s, _| {
            s.turn().active_seat == Some(SeatId(3))
        });
        assert_eq!(lost(s), 2 * limit);
    }
    assert_eq!(sim.state_hash(), saved.state_hash());

    // Live: no limit, before a fall or after the new life starts in the same place.
    let mut live = Sim::new(t, &init(sim::MatchMode::Live)).expect("valid init");
    let mut taken = 0;
    let mut lives = vec![];
    let mut events = vec![];
    for _ in 0..3_000 {
        events.clear();
        live.tick_multi(&[TickInput::default(); 4], &mut events);
        for e in &events {
            match e {
                SimEvent::Damage {
                    artificer: ArtificerId(3),
                    amount,
                    ..
                } => taken += amount,
                SimEvent::Respawned {
                    artificer: ArtificerId(3),
                    ..
                } => lives.push(std::mem::take(&mut taken)),
                _ => {}
            }
        }
    }
    assert!(lives.iter().any(|n| *n > limit), "{lives:?}");
    Sim::restore(live.tables().clone(), &live.snapshot()).expect("a good save");
}

/// P3c (Fable's review of `contact_artificers`): a capped hazard whose per-turn cap is spent no
/// longer hides an uncapped one touched at the same time. Artificer 0 stands across a capped
/// 6 HP/s plate (Ember-like) and an uncapped 4 HP/s one (Acid-like): after 20 from the capped
/// plate, the uncapped one keeps hurting it.
#[test]
fn a_spent_contact_cap_does_not_hide_an_uncapped_hazard() {
    const EMBER: MatId = MatId(1); // Bedrock, made a capped 6 HP/s plate
    const ACID: MatId = MatId(2); // Stone, made an uncapped 4 HP/s plate
    let mut t = (*tables()).clone();
    t.materials[usize::from(EMBER.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 6,
        kind: DamageKind::Burn,
        turn_cap: Some(20),
    });
    t.materials[usize::from(ACID.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 4,
        kind: DamageKind::Corrode,
        turn_cap: None,
    });
    let mut lv = level(vec![(100, 286), (400, 286)]);
    // Artificer 0's feet span x 96..=103: the left half on Ember (the floor), the right on Acid.
    set(&mut lv, 100, 287, 110, 287, ACID);
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: config(120, 300),
        level: lv,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(Arc::new(t), &init).expect("valid init");
    // Seat 0's whole turn (5 s Action, timed out). Ember alone would stop at 20 after 3.3 s;
    // Acid's 4 HP/s keeps going for the rest of it.
    let ev = run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(1)),
    );
    let by = |want: DamageKind| -> u32 {
        ev.iter()
            .filter_map(|e| match *e {
                SimEvent::Damage {
                    artificer: ArtificerId(0),
                    amount,
                    kind,
                    ..
                } if kind == want => Some(u32::from(amount)),
                _ => None,
            })
            .sum()
    };
    assert_eq!(
        by(DamageKind::Burn),
        20,
        "the capped plate stops at its cap"
    );
    assert!(
        by(DamageKind::Corrode) >= 4,
        "the uncapped plate keeps hurting once the cap is spent: {} Corrode, {} HP",
        by(DamageKind::Corrode),
        wiz(&sim, 0).hp
    );
}

/// P3c (Fable's review): contact damage is scaled by statuses per second, not per tick. Each
/// tick deals 0 or 1 HP, so scaling that integer made a Wet artificer (−50% Burn) immune to every
/// Burn contact. A Wet artificer in a 15 HP/s Burn pool loses about 7 HP/s; an Oiled one (+100%)
/// about 30 HP/s.
#[test]
fn wet_halves_and_oiled_doubles_contact_burn() {
    const WET_LAVA: MatId = MatId(2); // Stone: 15 HP/s Burn that also keeps a Wet coat on
    const OILY_LAVA: MatId = MatId(3); // Dirt: 15 HP/s Burn that keeps an Oiled coat on
    let mut t = (*tables()).clone();
    let pct = |kind, pct| sim::tables::StatusMod::DamageTakenPct { kind, pct };
    t.statuses = vec![
        sim::tables::StatusProps {
            kind: StatusKind::Wet,
            threshold: 30,
            duration_turns: 2,
            modifiers: vec![pct(DamageKind::Burn, -50), pct(DamageKind::Shock, 100)],
        },
        sim::tables::StatusProps {
            kind: StatusKind::Oiled,
            threshold: 30,
            duration_turns: 3,
            modifiers: vec![pct(DamageKind::Burn, 100)],
        },
    ];
    let lava = Some(sim::tables::ContactDamage {
        hp_per_second: 15,
        kind: DamageKind::Burn,
        turn_cap: None,
    });
    t.materials[usize::from(WET_LAVA.0)].contact_damage = lava;
    t.materials[usize::from(WET_LAVA.0)].stain = Some(StainProps {
        kind: StatusKind::Wet,
        rate: 10,
    });
    t.materials[usize::from(OILY_LAVA.0)].contact_damage = lava;
    t.materials[usize::from(OILY_LAVA.0)].stain = Some(StainProps {
        kind: StatusKind::Oiled,
        rate: 10,
    });
    let mut lv = level(vec![(100, 286), (400, 286)]);
    set(&mut lv, 80, 287, 120, 287, WET_LAVA);
    set(&mut lv, 380, 287, 420, 287, OILY_LAVA);
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: config(200, 300),
        level: lv,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(Arc::new(t), &init).expect("valid init");
    // Two seconds standing still.
    let mut n = 0;
    run(
        &mut sim,
        120,
        |_| TickInput::default(),
        |_, _| {
            n += 1;
            n >= 120
        },
    );
    let wet = 200 - wiz(&sim, 0).hp;
    let oiled = 200 - wiz(&sim, 1).hp;
    assert!((13..=17).contains(&wet), "Wet: ~7 HP/s, lost {wet} in 2 s");
    assert!(
        (56..=61).contains(&oiled),
        "Oiled: ~30 HP/s, lost {oiled} in 2 s"
    );
}

/// P3c (Neon's ruling): when the rotation's artificer on a multi-artificer seat is knocked out by its
/// own turn-start status damage, the seat's next living artificer takes the turn; the seat is not
/// skipped. Seat 0 has artificers 0 and 1; artificer 1 stands on a plate that sets it Burning (10 at
/// turn start, 10 HP). Seat 0's second turn rotates to artificer 1, which burns out, so artificer 0
/// is asked to act in that same turn.
#[test]
fn a_turn_start_ko_hands_the_turn_to_the_seats_next_artificer() {
    const EMBERS: MatId = MatId(2); // Stone: sets Burning, deals no contact damage
    let mut t = (*tables()).clone();
    t.statuses = vec![sim::tables::StatusProps {
        kind: StatusKind::Burning,
        threshold: 40,
        duration_turns: 2,
        modifiers: vec![sim::tables::StatusMod::StartOfTurnDamage(10)],
    }];
    t.materials[usize::from(EMBERS.0)].stain = Some(StainProps {
        kind: StatusKind::Burning,
        rate: 25,
    });
    let mut lv = level(vec![(100, 286), (250, 286), (400, 286)]);
    set(&mut lv, 240, 287, 260, 287, EMBERS);
    let seat = |team, artificers| SeatInit {
        team: TeamId(team),
        artificers,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: SEED,
        config: config(10, 60),
        level: lv,
        seats: vec![seat(0, 2), seat(1, 1)],
    };
    let mut sim = Sim::new(Arc::new(t), &init).expect("valid init");
    let action = |seat: u8| {
        move |s: &Sim, _: &[SimEvent]| {
            s.turn().active_seat == Some(SeatId(seat)) && s.turn().phase == TurnPhase::Action
        }
    };
    // Seat 0's first turn (artificer 0), then seat 1's, both timed out.
    run(&mut sim, 3000, |_| TickInput::default(), action(0));
    assert_eq!(sim.turn().active_artificer, Some(ArtificerId(0)));
    run(&mut sim, 3000, |_| TickInput::default(), action(1));
    // Up to the next turn handed over, whoever's it is.
    let mut ev = run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |_, e| e.iter().any(|e| matches!(e, SimEvent::TurnBegan { .. })),
    );
    ev.extend(run(
        &mut sim,
        3000,
        |_| TickInput::default(),
        |s, _| s.turn().phase == TurnPhase::Action,
    ));
    assert!(!wiz(&sim, 1).alive, "wizard 1 burned out at its turn start");
    assert!(
        ev.iter().any(|e| matches!(
            e,
            SimEvent::Knockout {
                artificer: ArtificerId(1),
                ..
            }
        )),
        "{ev:?}"
    );
    assert!(
        ev.contains(&SimEvent::TurnBegan {
            seat: SeatId(0),
            artificer: ArtificerId(0),
        }),
        "{ev:?}"
    );
    assert_eq!(
        sim.turn().active_seat,
        Some(SeatId(0)),
        "seat 0 is not skipped"
    );
    assert_eq!(sim.turn().active_artificer, Some(ArtificerId(0)));
    assert_eq!(sim.turn().phase, TurnPhase::Action);
    assert!(sim.needs() != Needs::Finished(Outcome::Win(TeamId(1))));
    // The turn counts once: seat 0, seat 1, seat 0 again.
    assert_eq!(sim.turn().turn, 2);
}

/// Q4-1: in non-Sandbox matches, spells with base `spell_cooldown(pts) >= 3` start on `cd 1` for
/// both seats (ready on each artificer's second turn); all other spells start on `cd 0`. Sandbox
/// starts every spell on `cd 0`.
#[test]
fn q4_1_heavy_spells_start_on_cd_1_in_matches_and_0_in_sandbox() {
    let mut t = (*tables()).clone();
    // Add a 9-pt delivery module (spell_cooldown(9) == 3).
    let heavy_mod = t.modules.len() as u8;
    let mut m = t.modules[0].clone();
    m.id = "heavy_9pt".into();
    m.pts = 9;
    t.modules.push(m);
    let t = Arc::new(t);

    let mut b = book();
    // Slot 0: 3-pt (0 CD), Slot 1: 1-pt (0 CD), Slot 2: 7-pt (2 CD), Slot 3: 9-pt (3 CD).
    b.spells[3] = SpellRef(vec![ModuleRef {
        module: heavy_mod,
        material: None,
    }]);
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: b.clone(),
        tombstone: TombstoneMask::SOLID,
    };

    // 1. Sandbox: every spell starts at cd 0.
    let sb_init = MatchInit {
        seed: SEED,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            ..config(120, 600)
        },
        level: level(vec![(100, 286)]),
        seats: vec![seat(0)],
    };
    let sb = Sim::new(t.clone(), &sb_init).expect("sandbox init");
    assert_eq!(
        sb.artificers()[0].cooldowns,
        [0, 0, 0, 0, 0, 0, 0],
        "sandbox keeps 0"
    );

    // Only the 9-weight recipe warms up. Keys 6 and 7 carry light spells.
    let duel_init = MatchInit {
        seed: SEED,
        config: config(120, 600),
        level: level(vec![(100, 286), (400, 286)]),
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(t, &duel_init).expect("duel init");
    assert_eq!(
        wiz(&sim, 0).cooldowns,
        [0, 0, 0, 1, 0, 0, 0],
        "seat 0 turn 1"
    );
    assert_eq!(
        wiz(&sim, 1).cooldowns,
        [0, 0, 0, 1, 0, 0, 0],
        "seat 1 turn 1"
    );

    // Round 1: seat 0 cannot cast slot 3 on turn 1; passing ticks it 1 -> 0.
    settle(&mut sim);
    assert_eq!(sim.turn().active_seat, Some(SeatId(0)));
    let ev = run(&mut sim, 1, |_| cast(3, 100, 0x2000), |_, _| true);
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(0),
        reason: RejectReason::OnCooldown { turns: 1 }
    }));
    run(&mut sim, 1, |_| act(Act::EndTurn, 0), |_, _| true);

    // Seat 1's first turn: still cd 1 on slot 3; passing ticks them 1 -> 0.
    run(
        &mut sim,
        2000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(1)) && s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(
        wiz(&sim, 1).cooldowns,
        [0, 0, 0, 1, 0, 0, 0],
        "seat 1 still cd 1"
    );
    let ev = run(&mut sim, 1, |_| cast(3, 100, 0x6000), |_, _| true);
    assert!(ev.contains(&SimEvent::InputRejected {
        seat: SeatId(1),
        reason: RejectReason::OnCooldown { turns: 1 }
    }));
    run(&mut sim, 1, |_| act(Act::EndTurn, 0), |_, _| true);

    // Round 2: both seats now have slot 3 ready (cd 0).
    run(
        &mut sim,
        2000,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(0)) && s.turn().phase == TurnPhase::Action,
    );
    assert_eq!(
        wiz(&sim, 0).cooldowns,
        [0, 0, 0, 0, 0, 0, 0],
        "seat 0 ready T2"
    );
    assert_eq!(
        wiz(&sim, 1).cooldowns,
        [0, 0, 0, 0, 0, 0, 0],
        "seat 1 ready T2"
    );
    let ev = run(&mut sim, 1, |_| cast(3, 100, 0x2000), |_, _| true);
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 3, .. })),
        "seat 0 casts heavy spell on its second turn: {ev:?}"
    );
}

/// Q4-6: a non-active artificer KO'd by world damage during `TurnIntro` or early `Action` ends the
/// decided match promptly so the survivor never plays a dead turn.
#[test]
fn q4_6_non_active_ko_in_intro_or_action_ends_decided_match_promptly() {
    const LAVA: MatId = MatId(2); // Stone repurposed as a 60 HP/s hot floor
    let mut t = (*tables()).clone();
    t.materials[usize::from(LAVA.0)].contact_damage = Some(sim::tables::ContactDamage {
        hp_per_second: 60,
        kind: DamageKind::Burn,
        turn_cap: None,
    });
    let t = Arc::new(t);
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: book(),
        tombstone: TombstoneMask::SOLID,
    };

    // Case 1: non-active artificer 0 dies during Turn 2's TurnIntro (seat 1's turn).
    // Artificer 0 spawns on LAVA (60 HP/s = 1 HP/tick) with 140 HP: Turn 1 has 60 intro + 1 action +
    // 60 resolve = 121 ticks (19 HP left when Turn 2 TurnIntro begins), so artificer 0 hits 0 HP on
    // tick 19 of Turn 2's TurnIntro — seat 1 must NEVER be asked for Action input.
    let mut lv1 = level(vec![(100, 286), (400, 286)]);
    set(&mut lv1, 90, 287, 110, 287, LAVA);
    let init1 = MatchInit {
        seed: SEED,
        config: config(140, 600),
        level: lv1,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim1 = Sim::new(t.clone(), &init1).expect("init");
    settle(&mut sim1);
    assert_eq!(sim1.turn().active_seat, Some(SeatId(0)));
    // Seat 0 passes immediately on Turn 1.
    run(&mut sim1, 1, |_| act(Act::EndTurn, 0), |_, _| true);
    let mut asked_seat1 = false;
    let ev1 = run(
        &mut sim1,
        500,
        |s| {
            if s.turn().active_seat == Some(SeatId(1)) {
                asked_seat1 = true;
            }
            TickInput::default()
        },
        |_, _| false,
    );
    assert!(!asked_seat1, "seat 1 must never play a dead turn");
    assert_eq!(sim1.needs(), Needs::Finished(Outcome::Win(TeamId(1))));
    assert!(ev1.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(1))
    }));
    // Aborted Turn 2 rolled back so turn count matches the 1 TurnResolve hash.
    assert_eq!(sim1.turn().turn, 0);

    // Case 2: non-active artificer 0 dies during early Action of Turn 2 (seat 1's turn).
    // With 190 HP: 121 + 60 = 181 ticks of damage by Turn 2 Action start (9 HP left); artificer 0
    // hits 0 HP 9 ticks into seat 1's Action -> Action ends into TurnResolve immediately instead
    // of running the 600-tick Action timer.
    let mut lv2 = level(vec![(100, 286), (400, 286)]);
    set(&mut lv2, 90, 287, 110, 287, LAVA);
    let init2 = MatchInit {
        seed: SEED,
        config: config(190, 600),
        level: lv2,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim2 = Sim::new(t, &init2).expect("init");
    settle(&mut sim2);
    run(&mut sim2, 1, |_| act(Act::EndTurn, 0), |_, _| true);
    run(
        &mut sim2,
        500,
        |_| TickInput::default(),
        |s, _| s.turn().active_seat == Some(SeatId(1)) && s.turn().phase == TurnPhase::Action,
    );
    let action_start_tick = sim2.tick_count();
    let ev2 = run(&mut sim2, 500, |_| TickInput::default(), |_, _| false);
    assert_eq!(sim2.needs(), Needs::Finished(Outcome::Win(TeamId(1))));
    assert!(ev2.contains(&SimEvent::MatchEnded {
        outcome: Outcome::Win(TeamId(1))
    }));
    let elapsed = sim2.tick_count() - action_start_tick;
    assert!(
        elapsed < 100,
        "decided Action should end in ~9 + 60 ticks, not wait for 600-tick timer (took {elapsed})"
    );
}

/// Q4-8: falling powder grains (e.g. Ember from burning wood) passing through a grounded artificer's
/// hitbox must never trigger `unstick` to teleport the artificer upward; settled powder at the feet
/// still lifts gently within `STEP_UP`.
#[test]
fn q4_8_falling_powder_does_not_levitate_grounded_artificer() {
    let mut t = (*tables()).clone();
    // Add a falling Powder material (like Ember) by cloning an existing row.
    let ember = MatId(t.materials.len() as u8);
    let mut m = t.materials[usize::from(STONE.0)].clone();
    m.name = "Ember".into();
    m.glyph = b'*';
    m.phase = sim::Phase::Powder;
    m.density = 150;
    m.hardness = 10;
    t.materials.push(m);
    let t = Arc::new(t);
    let mut lv = level(vec![(100, 286)]);
    // Artificer 0 stands on a small ledge at x=102..106, y=287 so column 96..101 is open air below.
    set(&mut lv, 90, 287, 101, 287, MatId::AIR);
    // Drop a stream of falling Ember pixels down column 96 (left edge of artificer's hitbox) from
    // above its head.
    for y in [260, 264, 268, 272, 276] {
        set(&mut lv, 96, y, 96, y, ember);
    }
    let init = MatchInit {
        seed: SEED,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            ..config(120, 600)
        },
        level: lv,
        seats: vec![SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: book(),
            tombstone: TombstoneMask::SOLID,
        }],
    };
    let mut sim = Sim::new(t, &init).expect("init");
    let start_y = wiz(&sim, 0).pos.y;
    let mut min_y = start_y;
    run(
        &mut sim,
        60,
        |_| TickInput::default(),
        |s, _| {
            min_y = min_y.min(wiz(s, 0).pos.y);
            false
        },
    );
    assert_eq!(
        min_y, start_y,
        "falling powder must not lift wizard upward (start y={start_y}, min y={min_y})"
    );
    assert!(wiz(&sim, 0).grounded, "wizard stays grounded");
}

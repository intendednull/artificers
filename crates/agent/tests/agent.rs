//! E1 tests on the shipped content and starter maps: the aim preview against the sim's own
//! projectile integration, observation determinism and size, controllers.

use std::sync::Arc;

use agent::aim::{HUD_TICKS, Launch, PreviewEnd, ShotParams, preview};
use agent::obs::{Detail, observe};
use agent::{Controller, MatchInfo, Step, TurnPlan, angle_from_decideg};
use sim::{Act, MatchConfig, Needs, SeatId, Sim, TeamId, TickInput, TurnPhase};

fn tables() -> Arc<sim::Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

/// A duel on a starter map, advanced to the first `Action` phase.
fn duel(map: &str, seed: u64, wind: sim::WindPreset) -> (Sim, MatchInfo) {
    let t = tables();
    let levels = content::builtin::levels().expect("maps decode");
    let (_, level) = levels.iter().find(|(id, _)| *id == map).expect("map");
    let seats: Vec<content::LocalSeat> = (0..2)
        .map(|i| content::LocalSeat {
            team: TeamId(i),
            spellbook: t.default_spellbook.clone(),
            skin: None,
        })
        .collect();
    let config = MatchConfig {
        wind,
        ..MatchConfig::duel()
    };
    let (start, blobs) = content::local_start(seed, config, level, &seats).expect("start");
    let init = content::resolve(&start, &blobs, &t).expect("resolves");
    let mut sim = Sim::new(t, &init).expect("sim");
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
    }
    (sim, MatchInfo::from_init(&init))
}

/// Ticks until the next `Action` phase; panics if the match ends first.
fn to_action(sim: &mut Sim) {
    let mut ev = Vec::new();
    for _ in 0..20_000 {
        if sim.turn().phase == TurnPhase::Action {
            return;
        }
        assert!(
            sim.turn().outcome.is_none(),
            "match ended: {:?}",
            sim.turn()
        );
        tick(sim, TickInput::default(), &mut ev);
    }
    panic!("no Action phase within 20 000 ticks");
}

fn tick(sim: &mut Sim, input: TickInput, ev: &mut Vec<sim::SimEvent>) {
    let i = match sim.needs() {
        Needs::Input(_) => input,
        _ => TickInput::default(),
    };
    sim.tick(i, ev);
}

/// The preview's points are exactly where the sim puts the body, tick by tick, for every wand,
/// a fan of angles and powers, both maps and three winds; and it ends when the body does.
#[test]
#[ignore = "the agent mirror is superseded by Sim::preview_shot (A3, tested in content/tests); E1 deletes the mirror"]
fn preview_matches_the_sim() {
    let mut compared = 0;
    let mut ended = 0;
    for map in ["drowned_apothecary", "gallows_bridges"] {
        for (seed, wind) in [
            (3, sim::WindPreset::Calm),
            (4, sim::WindPreset::Gusty),
            (5, sim::WindPreset::Gale),
        ] {
            let (sim0, info) = duel(map, seed, wind);
            let me = sim0.turn().active_wizard.expect("active");
            let seat = sim0.turn().active_seat.expect("seat");
            let book = info.book(seat).expect("book").clone();
            let launch = Launch::now(&sim0, info.config.gravity.pct(), me).expect("launch");
            for wand in 0..4u8 {
                let shot = ShotParams::of_wand(sim0.tables(), &book.wands[usize::from(wand)].0)
                    .expect("delivery");
                for dd in (0..3600).step_by(225) {
                    for power in [20u8, 55, 100] {
                        let aim = angle_from_decideg(dd);
                        let p = preview(&sim0, &launch, &shot, aim, power, HUD_TICKS);
                        let mut sim = sim0.clone();
                        let mut ev = Vec::new();
                        let cast = TickInput {
                            buttons: 0,
                            aim,
                            act: Some(Act::Cast {
                                wand,
                                power,
                                overcast: false,
                            }),
                        };
                        tick(&mut sim, cast, &mut ev);
                        assert!(
                            !ev.iter()
                                .any(|e| matches!(e, sim::SimEvent::InputRejected { .. })),
                            "{map} wand {wand}: cast rejected"
                        );
                        let k = if shot.copies >= 3 { 1 } else { 0 };
                        let first = sim.bodies().first().map(|b| b.id);
                        let Some(first) = first else {
                            // Consumed on the cast tick.
                            assert!(p.points.is_empty(), "{map} wand {wand} {dd} {power}");
                            assert_ne!(p.end, PreviewEnd::Flying);
                            ended += 1;
                            continue;
                        };
                        let id = sim::BodyId(first.0 + k);
                        for (i, want) in p.points.iter().enumerate() {
                            if i > 0 {
                                tick(&mut sim, TickInput::default(), &mut ev);
                            }
                            let got = sim.bodies().into_iter().find(|b| b.id == id);
                            let got = got.unwrap_or_else(|| {
                                panic!("{map} wand {wand} {dd} {power}: body gone at {i}")
                            });
                            assert_eq!(got.pos, *want, "{map} wand {wand} {dd}/10° {power}% t{i}");
                            compared += 1;
                        }
                        if p.end != PreviewEnd::Flying {
                            tick(&mut sim, TickInput::default(), &mut ev);
                            assert!(
                                !sim.bodies().iter().any(|b| b.id == id),
                                "{map} wand {wand} {dd} {power}: preview ended {:?} but body flies",
                                p.end
                            );
                            ended += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(compared > 10_000, "compared {compared} points");
    assert!(ended > 100, "{ended} flights ended inside the preview");
}

/// Same state → byte-identical observation; every level within its token target.
#[test]
fn observations_are_deterministic_and_within_targets() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        let (sim, info) = duel(map, 7, sim::WindPreset::Gusty);
        let events = vec!["T1 W1 to act".to_string()];
        for detail in [Detail::Brief, Detail::Standard, Detail::Full] {
            for seat in [SeatId(0), SeatId(1)] {
                let a = observe(&sim, &info, seat, detail, &events).to_json();
                let b = observe(&sim.clone(), &info, seat, detail, &events).to_json();
                assert_eq!(a, b);
                let tokens = a.len().div_ceil(4);
                assert!(
                    tokens <= detail.token_target(),
                    "{map} {detail:?}: ~{tokens} tokens > {}",
                    detail.token_target()
                );
            }
        }
        let o = observe(&sim, &info, SeatId(0), Detail::Standard, &[]);
        let map = o.map.expect("standard has a map");
        assert_eq!(map.rows.len(), 36);
        assert!(map.rows.iter().all(|r| r.chars().count() == 64));
        assert!(map.legend.contains_key("1") && map.legend.contains_key("2"));
        let local = o.local.expect("standard has a local map");
        assert_eq!((local.rows.len(), local.rows[0].len()), (32, 48));
        assert_eq!(o.skyline.expect("skyline").len(), 64);
        let full = observe(&sim, &info, SeatId(0), Detail::Full, &[]);
        assert_eq!(full.map_fine.expect("full map").rows.len(), 72);
        let brief = observe(&sim, &info, SeatId(0), Detail::Brief, &[]);
        assert!(brief.map.is_none() && brief.local.is_none() && brief.skyline.is_none());
    }
}

/// A one-pixel hazard survives 8× downsampling (priority, not majority).
#[test]
fn downsampling_keeps_a_single_hazard_cell() {
    let (sim, _) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let w = sim.wizards();
    let m = agent::obs::glyph_map(&sim, &w, sim::Px { x: 0, y: 0 }, 8, 64, 36);
    // The full-resolution map of the same area has every glyph the coarse one has.
    let fine = agent::obs::glyph_map(&sim, &w, sim::Px { x: 0, y: 0 }, 1, 512, 288);
    for g in m.legend.keys() {
        assert!(fine.legend.contains_key(g), "{g}");
    }
    // Every dangerous material present anywhere appears in the coarse legend.
    for (g, name) in &fine.legend {
        let mat = sim.tables().materials.iter().find(|p| &p.name == name);
        if let Some(p) = mat
            && (p
                .tags
                .intersects(sim::tables::MatTags::HAZARD | sim::tables::MatTags::EXPLOSIVE))
        {
            assert!(m.legend.contains_key(g), "{name} lost in downsampling");
        }
    }
}

fn run_plan(sim: &mut Sim, info: &MatchInfo, plan: &TurnPlan) -> Controller {
    let seat = sim.turn().active_seat.expect("seat");
    plan.check(sim, info, sim.turn().active_wizard.expect("w"))
        .expect("plan is legal");
    let mut ctl = Controller::new(seat);
    ctl.set_plan(sim, plan);
    let turn = sim.turn().turn;
    let mut ev = Vec::new();
    for _ in 0..10_000 {
        if sim.turn().turn != turn || sim.turn().phase == TurnPhase::TurnResolve {
            break;
        }
        ev.clear();
        let input = match sim.needs() {
            Needs::Input(s) if s == seat => ctl.input(sim, info),
            _ => TickInput::default(),
        };
        sim.tick(input, &mut ev);
        ctl.observe(&ev);
        assert!(
            !ev.iter()
                .any(|e| matches!(e, sim::SimEvent::InputRejected { .. })),
            "controller input rejected: {ev:?}"
        );
    }
    ctl
}

/// Movement steps report where they ended; a walk moves the wizard; the plan passes when it
/// runs out; a cast then retreats.
#[test]
fn controllers_run_movement_and_casts() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let me = sim.turn().active_wizard.expect("w");
    let start = sim.wizards().into_iter().find(|w| w.id == me).expect("me");
    let room = agent::world::walk_room(&sim, &start, 1, 64)
        .max(agent::world::walk_room(&sim, &start, -1, 64));
    assert!(room > 4, "spawn has walking room");
    let dir = if agent::world::walk_room(&sim, &start, 1, 64) >= room {
        1
    } else {
        -1
    };
    let target = start.pos.x + dir * (room - 2).min(20);
    let plan = TurnPlan::from_json(&format!(
        r#"[{{"move_to": {{"x": {target}, "y": {}, "max_ticks": 200}}}},
            {{"hover": {{"ticks": 10}}}},
            {{"wait": {{"ticks": 30}}}},
            {{"cast": {{"wand": 1, "aim_deg": 45, "power": 0.5, "retreat": "stay"}}}}]"#,
        start.pos.y
    ))
    .expect("parses");
    let ctl = run_plan(&mut sim, &info, &plan);
    let r = ctl.reports();
    assert_eq!(r.len(), 4, "{r:?}");
    assert!(r[0].ok, "{r:?}");
    assert!((r[0].ended_at[0] - target).abs() <= 2, "{r:?}");
    assert!(r.iter().all(|r| r.ok), "{r:?}");

    // Next turn (the other seat): a plan without a final step passes on its own.
    to_action(&mut sim);
    let plan = TurnPlan {
        steps: vec![Step::Wait { ticks: 5 }],
    };
    let ctl = run_plan(&mut sim, &info, &plan);
    assert_eq!(ctl.reports().len(), 1, "{:?}", ctl.reports());
    assert!(ctl.reports()[0].ok);
    // The automatic end_turn passed: straight to TurnResolve, no Retreat.
    assert_eq!(sim.turn().phase, TurnPhase::TurnResolve);
}

/// A cast the sim would refuse is reported with a specific reason and never sent.
#[test]
fn illegal_casts_are_reported_not_sent() {
    let (mut sim, info) = duel("gallows_bridges", 7, sim::WindPreset::Calm);
    let me = sim.turn().active_wizard.expect("w");
    // Brimstone Mortar (wand 3) costs 65; cast it, then next own turn it is on cooldown.
    let mortar = TurnPlan::from_json(
        r#"[{"cast": {"wand": 3, "aim_deg": 90, "power": 0.3, "retreat": "stay"}}]"#,
    )
    .expect("parses");
    run_plan(&mut sim, &info, &mortar);
    for _ in 0..2 {
        // Skip the other seat's turn by passing.
        to_action(&mut sim);
        if sim.turn().active_wizard == Some(me) {
            break;
        }
        run_plan(
            &mut sim,
            &info,
            &TurnPlan {
                steps: vec![Step::EndTurn],
            },
        );
    }
    assert_eq!(sim.turn().active_wizard, Some(me));
    let e = mortar.check(&sim, &info, me).expect_err("on cooldown");
    assert!(e.message.contains("wand 3 is on cooldown for"), "{e}");
    // Run anyway (bypassing check): reported, not sent; then the plan passes.
    let seat = sim.turn().active_seat.expect("seat");
    let mut ctl = Controller::new(seat);
    ctl.set_plan(&sim, &mortar);
    let input = ctl.input(&sim, &info);
    assert_eq!(input.act, Some(Act::EndTurn));
    assert!(!ctl.reports()[0].ok);
    assert!(
        ctl.reports()[0]
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("cooldown")
    );
}

/// The `Sim::preview_shot`-shaped wrapper agrees with the raw preview and keeps its contract:
/// cooldown and mana do not block it; bad arguments are errors, not panics.
#[test]
fn shot_preview_wrapper_follows_the_sim_contract() {
    let (sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Gusty);
    let me = sim.turn().active_wizard.expect("w");
    let mut out = sim::ShotPreview::default();
    for wand in 0..4u8 {
        agent::aim::shot_preview(
            &sim,
            &info,
            me,
            wand,
            angle_from_decideg(450),
            70,
            HUD_TICKS as u16,
            &mut out,
        )
        .expect("previews");
        // Instant deliveries trace one point per pixel step, not per tick.
        assert!(out.instant || out.path.len() <= HUD_TICKS as usize);
        assert!(!out.overcast, "full mana at the start");
        // Sim semantics (A3): the path ends at the impact, so the impact tick is the path length;
        // instant deliveries report tick 0.
        if let Some(i) = out.impact {
            if out.instant {
                assert_eq!(i.tick, 0);
            } else {
                assert_eq!(usize::from(i.tick), out.path.len());
            }
        }
    }
    use sim::RejectReason::{BadPower, BadTarget, BadWand};
    let mut call =
        |w, wand, power| agent::aim::shot_preview(&sim, &info, w, wand, 0, power, 36, &mut out);
    assert_eq!(call(sim::WizardId(9), 0, 50), Err(BadTarget));
    assert_eq!(call(me, 4, 50), Err(BadWand));
    assert_eq!(call(me, 0, 0), Err(BadPower));
    assert_eq!(call(me, 0, 101), Err(BadPower));
}

/// Regression (seat-0 bug): every retreat policy, cast from each wizard's spawn on both maps,
/// never carries its own wizard off the grid. W1's spawns sit near the left edge; `flee` used to
/// hop the border wall and drift out (a ring-out in every Tactical verification replay, so the
/// bot passed every turn as seat 0).
#[test]
fn retreats_never_ring_out_their_own_wizard() {
    let policies = ["flee", "left", "right", "hover_left", "hover_right", "stay"];
    for map in ["drowned_apothecary", "gallows_bridges"] {
        for seed in 0..4u64 {
            let (sim0, info) = duel(map, seed, sim::WindPreset::Calm);
            // Each seat's first Action phase.
            let mut sims = vec![sim0.clone()];
            let mut s1 = sim0.clone();
            run_plan(
                &mut s1,
                &info,
                &TurnPlan {
                    steps: vec![Step::EndTurn],
                },
            );
            to_action(&mut s1);
            sims.push(s1);
            for base in &sims {
                let me = base.turn().active_wizard.expect("w");
                let x = base
                    .wizards()
                    .into_iter()
                    .find(|w| w.id == me)
                    .expect("me")
                    .pos
                    .x;
                // Shoot straight up and weakly, away from both edges' concerns.
                for p in policies {
                    let mut sim = base.clone();
                    let plan = TurnPlan::from_json(&format!(
                        r#"[{{"cast": {{"wand": 1, "aim_deg": 90, "power": 0.15, "retreat": "{p}"}}}}]"#
                    ))
                    .expect("parses");
                    run_plan(&mut sim, &info, &plan);
                    let w = sim.wizards().into_iter().find(|w| w.id == me).expect("me");
                    let (gw, _) = sim.size();
                    assert!(
                        w.alive && w.pos.x >= 4 && w.pos.x < i32::from(gw) - 4,
                        "{map} seed {seed} {me:?} (spawn x {x}) retreat {p}: ended at {:?}, alive {}",
                        w.pos,
                        w.alive
                    );
                }
            }
        }
    }
}

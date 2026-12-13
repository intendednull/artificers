//! E1 tests on the shipped content and starter maps: the HUD arc, observation determinism and
//! size, controllers and retreats.

use std::sync::Arc;

use agent::aim::HUD_TICKS;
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
    let w = sim.artificers();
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
    plan.check(sim, info, sim.turn().active_artificer.expect("w"))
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

/// Movement steps report where they ended; a walk moves the artificer; the plan passes when it
/// runs out; a cast then retreats.
#[test]
fn controllers_run_movement_and_casts() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let me = sim.turn().active_artificer.expect("w");
    let start = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == me)
        .expect("me");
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
    let me = sim.turn().active_artificer.expect("w");
    // Q4-1: Brimstone Mortar (Ignis 5+2 spell 5, 9 pts -> 3 CD) starts on cd 1 on turn 1; advance
    // one round so it is ready to test the self-blast guard and its full 3-turn post-cast cooldown.
    for _ in 0..2 {
        run_plan(
            &mut sim,
            &info,
            &TurnPlan {
                steps: vec![Step::EndTurn],
            },
        );
        to_action(&mut sim);
    }
    assert_eq!(sim.turn().active_artificer, Some(me));
    let mortar = TurnPlan::from_json(
        r#"[{"cast": {"wand": 5, "aim_deg": 90, "power": 0.3, "retreat": "stay", "allow_self_blast": true}}]"#,
    )
    .expect("parses");
    // Without the flag the self-blast guard refuses it: a lob straight up comes back down.
    let guarded = TurnPlan::from_json(
        r#"[{"cast": {"wand": 5, "aim_deg": 90, "power": 0.3, "retreat": "stay"}}]"#,
    )
    .expect("parses");
    let seat0 = sim.turn().active_seat.expect("seat");
    let mut g = Controller::new(seat0);
    g.set_plan(&sim, &guarded);
    assert_eq!(
        g.input(&sim, &info).act,
        Some(Act::EndTurn),
        "{:?}",
        g.reports()
    );
    let why = g.reports()[0].reason.clone().unwrap_or_default();
    assert!(
        !g.reports()[0].ok && why.contains("allow_self_blast"),
        "{why}"
    );
    run_plan(&mut sim, &info, &mortar);
    for _ in 0..2 {
        // Skip the other seat's turn by passing.
        to_action(&mut sim);
        if sim.turn().active_artificer == Some(me) {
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
    assert_eq!(sim.turn().active_artificer, Some(me));
    let e = mortar.check(&sim, &info, me).expect_err("on cooldown");
    assert!(e.message.contains("wand 5 is on cooldown for"), "{e}");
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

/// The HUD arc is the sim's preview capped at 0.6 s (instant deliveries trace their ray), and
/// bad arguments come back as errors, not panics.
#[test]
fn hud_arc_is_the_sims_preview_capped_at_0_6_s() {
    let (sim, _) = duel("drowned_apothecary", 7, sim::WindPreset::Gusty);
    let me = sim.turn().active_artificer.expect("w");
    let mut out = sim::ShotPreview::default();
    let mut long = sim::ShotPreview::default();
    for wand in 0..4u8 {
        let aim = angle_from_decideg(450);
        agent::aim::hud_arc(&sim, me, wand, aim, 70, &mut out).expect("previews");
        sim.preview_shot(me, wand, aim, 70, 600, &mut long)
            .expect("previews");
        if !out.instant {
            assert!(out.path.len() <= usize::from(HUD_TICKS), "wand {wand}");
            assert_eq!(out.path[..], long.path[..out.path.len()], "wand {wand}");
        }
    }
    use sim::RejectReason::{BadPower, BadSpell, BadTarget};
    let mut call = |w, wand, power| agent::aim::hud_arc(&sim, w, wand, 0, power, &mut out);
    assert_eq!(call(sim::ArtificerId(9), 0, 50), Err(BadTarget));
    assert_eq!(call(me, 7, 50), Err(BadSpell));
    assert_eq!(call(me, 0, 0), Err(BadPower));
}

/// Regression (seat-0 bug): every retreat policy, cast from each artificer's spawn on both maps,
/// never carries its own artificer off the grid. W1's spawns sit near the left edge; `flee` used to
/// hop the border wall and drift out (a ring-out in every Tactical verification replay, so the
/// bot passed every turn as seat 0).
#[test]
fn retreats_never_ring_out_their_own_artificer() {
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
                let me = base.turn().active_artificer.expect("w");
                let x = base
                    .artificers()
                    .into_iter()
                    .find(|w| w.id == me)
                    .expect("me")
                    .pos
                    .x;
                // Shoot straight up into the sky so the shot cannot hit the caster during retreat.
                for p in policies {
                    let mut sim = base.clone();
                    let plan = TurnPlan::from_json(&format!(
                        r#"[{{"cast": {{"wand": 1, "aim_deg": 90, "power": 1.0, "retreat": "{p}"}}}}]"#
                    ))
                    .expect("parses");
                    run_plan(&mut sim, &info, &plan);
                    let w = sim
                        .artificers()
                        .into_iter()
                        .find(|w| w.id == me)
                        .expect("me");
                    let (gw, _) = sim.size();
                    // QA2 N1: a retreat is a short hop, not a trip across the map.
                    assert!(
                        (w.pos.x - x).abs() <= agent::control::RETREAT_MAX_PX + 8,
                        "{map} seed {seed} {me:?} retreat {p}: x {x} -> {}",
                        w.pos.x
                    );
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

/// A cast after a movement step that did not arrive is skipped (and the turn passes) unless
/// `only_if_arrived` is false; the failed step says how far it got.
#[test]
fn casts_wait_for_arrival_unless_told_otherwise() {
    for (flag, casts) in [("", false), (r#", "only_if_arrived": false"#, true)] {
        let (mut sim, info) = duel("gallows_bridges", 7, sim::WindPreset::Calm);
        let me = sim.turn().active_artificer.expect("w");
        let w = sim
            .artificers()
            .into_iter()
            .find(|w| w.id == me)
            .expect("me");
        let (mw, _) = sim.size();
        // Far across the map with one tick to get there: never arrives.
        let x = if w.pos.x < i32::from(mw) / 2 {
            i32::from(mw) - 40
        } else {
            40
        };
        let plan = TurnPlan::from_json(&format!(
            r#"[{{"move_to": {{"x": {x}, "y": {}, "max_ticks": 1}}}},
                {{"cast": {{"wand": 1, "aim_deg": 45, "power": 0.6, "allow_self_blast": true{flag}}}}}]"#,
            w.pos.y
        ))
        .expect("parses");
        let ctl = run_plan(&mut sim, &info, &plan);
        let r = ctl.reports();
        assert!(!r[0].ok, "{r:?}");
        assert!(
            r[0].reason
                .as_deref()
                .unwrap_or("")
                .contains("px from target"),
            "{r:?}"
        );
        assert_eq!(r[1].ok, casts, "{r:?}");
        if !casts {
            assert!(
                r[1].reason
                    .as_deref()
                    .unwrap_or("")
                    .contains("only_if_arrived"),
                "{r:?}"
            );
        }
    }
}

/// A hover that runs its gauge dry reports a partial step with the distance covered, never a
/// plain "ok".
#[test]
fn hover_reports_partial_and_displacement() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let plan = TurnPlan::from_json(r#"[{"hover": {"ticks": 600}}, "end_turn"]"#).expect("parses");
    let ctl = run_plan(&mut sim, &info, &plan);
    let r = &ctl.reports()[0];
    assert!(!r.ok && r.partial, "{r:?}");
    let why = r.reason.as_deref().unwrap_or("");
    assert!(why.contains("fuel") || why.contains("boxed in"), "{why}");
    assert_eq!(
        r.moved[1] == 0,
        why.starts_with("blocked"),
        "displacement matches the label: {r:?}"
    );
}

/// `rehearse` runs a plan's movement on a clone and stops where the cast would go out: the
/// same place the real run casts from.
#[test]
fn rehearsal_matches_the_real_movement() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let seat = sim.turn().active_seat.expect("seat");
    let me = sim.turn().active_artificer.expect("w");
    let plan = TurnPlan::from_json(
        r#"[{"hover": {"dir": "up", "ticks": 20}}, {"wait": {"ticks": 40}}, {"cast": {"wand": 1, "aim_deg": 45, "power": 0.6, "allow_self_blast": true}}]"#,
    )
    .expect("parses");
    let r = agent::rehearse(&sim, &info, seat, &plan.steps).expect("our action phase");
    assert_eq!(r.reports.len(), 2, "{:?}", r.reports);
    let real = run_plan(&mut sim, &info, &plan);
    assert_eq!(real.reports()[1].ended_at, r.reports[1].ended_at);
    let at = r
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == me)
        .expect("me")
        .pos;
    assert_eq!([at.x, at.y], real.reports()[2].ended_at);
}

/// QA2 N3: for movement plans on both maps and both seats, the rehearsal (what `preview --plan`
/// shows) ends exactly where the real run casts from, the caster is at rest when it casts from
/// the ground, and the shot never hits its own caster when the preview says it leaves cleanly.
#[test]
fn rehearsed_cast_position_is_the_real_one() {
    let plans = [
        r#"[{"walk": {"dir": "right", "px": 30}}]"#,
        r#"[{"walk": {"dir": "left", "px": 30}}]"#,
        r#"[{"move_to": {"x": DX60, "y": Y}}]"#,
        r#"[{"move_to": {"x": DXM60, "y": Y}}]"#,
        r#"[{"hover": {"dir": "up", "ticks": 15}}, {"walk": {"dir": "right", "px": 20}}]"#,
    ];
    let mut checked = 0;
    for map in ["drowned_apothecary", "gallows_bridges"] {
        for seed in 0..2u64 {
            let (sim0, info) = duel(map, seed, sim::WindPreset::Calm);
            let mut s1 = sim0.clone();
            run_plan(
                &mut s1,
                &info,
                &TurnPlan {
                    steps: vec![Step::EndTurn],
                },
            );
            to_action(&mut s1);
            for base in [&sim0, &s1] {
                let seat = base.turn().active_seat.expect("seat");
                let me = base.turn().active_artificer.expect("w");
                let w0 = base
                    .artificers()
                    .into_iter()
                    .find(|w| w.id == me)
                    .expect("me");
                for p in plans {
                    let moves = p
                        .replace("DXM60", &(w0.pos.x - 60).to_string())
                        .replace("DX60", &(w0.pos.x + 60).to_string())
                        .replace("Y", &w0.pos.y.to_string());
                    let text = format!(
                        r#"{},{{"cast": {{"wand": 1, "aim_deg": 60, "power": 0.6, "only_if_arrived": false, "allow_self_blast": true}}}}]"#,
                        moves.trim_end_matches(']')
                    );
                    let plan = TurnPlan::from_json(&text).expect("parses");
                    let r = agent::rehearse(base, &info, seat, &plan.steps).expect("action phase");
                    let at = r
                        .sim
                        .artificers()
                        .into_iter()
                        .find(|w| w.id == me)
                        .expect("me");
                    let mut sim = base.clone();
                    let real = run_plan(&mut sim, &info, &plan);
                    let cast = real.reports().last().expect("cast report");
                    assert_eq!(cast.name, "cast");
                    assert_eq!(
                        [at.pos.x, at.pos.y],
                        cast.ended_at,
                        "{map} seed {seed} seat {seat:?} {text}: rehearsal vs real"
                    );
                    if at.grounded {
                        assert_eq!(at.vx, 0, "{map} seed {seed} {text}: cast while sliding");
                    }
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 40);
}

/// QA2 N8: `retreat {"to": [x, y]}` holds its target; a mid-air target becomes the footing
/// under it (said in the cast's note) instead of a hover that bobs and drops back.
#[test]
fn retreat_to_holds_its_target() {
    for (dx, dy, midair) in [(16, 0, false), (8, 0, false), (12, -30, true)] {
        let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
        let me = sim.turn().active_artificer.expect("w");
        let w = sim
            .artificers()
            .into_iter()
            .find(|w| w.id == me)
            .expect("me");
        // Towards the middle of the map, along the spawn platform.
        let inward = if w.pos.x < i32::from(sim.size().0) / 2 {
            1
        } else {
            -1
        };
        let (tx, ty) = (w.pos.x + inward * dx, w.pos.y + dy);
        let plan = TurnPlan::from_json(&format!(
            r#"[{{"cast": {{"wand": 1, "aim_deg": 90, "power": 0.15, "allow_self_blast": true, "retreat": {{"to": [{tx}, {ty}]}}}}}}]"#
        ))
        .expect("parses");
        let ctl = run_plan(&mut sim, &info, &plan);
        let end = sim
            .artificers()
            .into_iter()
            .find(|w| w.id == me)
            .expect("me");
        let note = ctl.reports()[0].note.clone().unwrap_or_default();
        assert_eq!(note.contains("mid-air"), midair, "{note}");
        assert!(
            (end.pos.x - tx).abs() <= 2 && end.grounded,
            "to [{tx}, {ty}]: ended at {:?} grounded {}",
            end.pos,
            end.grounded
        );
        if !midair {
            assert!(
                (end.pos.y - ty).abs() <= 10,
                "to [{tx}, {ty}]: ended at {:?}",
                end.pos
            );
        }
    }
}

/// The local map's reported top-left is a rendered pixel (clamped to the grid), and the skyline
/// only lists surfaces a artificer could stand on.
#[test]
fn local_origin_is_clamped_and_skyline_is_standable() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        let (sim, info) = duel(map, 7, sim::WindPreset::Calm);
        let (w, h) = sim.size();
        for seat in [SeatId(0), SeatId(1)] {
            let o = observe(&sim, &info, seat, Detail::Standard, &[]);
            let l = o.local.expect("local");
            assert!(
                l.origin[0] >= 0 && l.origin[1] >= 0,
                "{map}: {:?}",
                l.origin
            );
            assert!(l.origin[0] + 96 <= i32::from(w) && l.origin[1] + 64 <= i32::from(h));
            for y in o.skyline.expect("skyline") {
                assert!(
                    y == i32::from(h) || y >= sim::ARTIFICER_H as i32,
                    "{map}: {y}"
                );
            }
            assert!(o.g_px_per_tick2 > 0.1 && o.g_px_per_tick2 < 0.3);
        }
    }
}

/// Neon's P3b danger rule: hot terrain within 8 px of the hitbox (or HP ≤ 25 %) puts a artificer in
/// danger; the observation says why.
#[test]
fn danger_flags_hot_terrain_within_eight_px() {
    use agent::world::{DANGER_PX, Danger, danger};
    let t = tables();
    let lava = sim::MatId(18);
    assert_eq!(t.mat(lava).map(|p| p.name.as_str()), Some("Lava"));
    let mut init = sim::MatchInit::duel(3, &t);
    // Feet at (100, 286) and (400, 286): hitboxes x 96..104 and 396..404, rows 273..287.
    init.level.spawns = vec![(100, 286), (400, 286)];
    let put = |init: &mut sim::MatchInit, x: usize, y: usize| {
        init.level.cells[y * 512 + x] = lava;
    };
    put(&mut init, 103 + 7, 280); // 7 px right of artificer 0's hitbox
    put(&mut init, 403 + DANGER_PX as usize + 1, 280); // 9 px right of artificer 1's
    let sim = Sim::new(t, &init).expect("sim");
    let wz = sim.artificers();
    assert_eq!(
        danger(&sim, &wz[0]),
        Some(Danger::Hot {
            mat: lava,
            burning: false,
            px: 7
        })
    );
    assert_eq!(danger(&sim, &wz[1]), None);
    let info = MatchInfo::from_init(&init);
    let obs = observe(&sim, &info, SeatId(0), Detail::Brief, &[]);
    assert_eq!(obs.artificers[0].danger.as_deref(), Some("Lava 7 px"));
    assert_eq!(obs.artificers[1].danger, None);
}

/// QA3 R4: observation's `blast_radius` matches the real detonation radius from the sim
/// (`heavy_mortar` + `lobbed_bomb` = 25 under Juice-2: r17 * 150%, not the unscaled 17).
#[test]
fn spell_blast_radius_matches_sim_explosion_radius() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    // Q4-1: advance one round so the 3-CD Brimstone Mortar (Ignis 5+2 slot 5) is off cooldown.
    for _ in 0..2 {
        run_plan(
            &mut sim,
            &info,
            &TurnPlan {
                steps: vec![Step::EndTurn],
            },
        );
        to_action(&mut sim);
    }
    let seat = sim.turn().active_seat.expect("seat");
    let obs = observe(&sim, &info, seat, Detail::Brief, &[]);
    let spell5 = obs.spells.iter().find(|w| w.slot == 5).expect("wand 5");
    assert_eq!(
        spell5.blast_radius,
        Some(25),
        "heavy_mortar + lobbed_bomb scales r17 * 150% -> r25"
    );
    // Fire spell 5 and confirm the sim emits Explosion { radius: 25 }.
    let mut ctl = Controller::new(seat);
    let plan = TurnPlan::from_json(
        r#"[{"cast": {"wand": 5, "aim_deg": 45, "power": 0.6, "retreat": "stay", "allow_self_blast": true}}]"#,
    )
    .expect("parses");
    ctl.set_plan(&sim, &plan);
    let mut explosion_r = None;
    let mut ev = Vec::new();
    for _ in 0..400 {
        ev.clear();
        let input = match sim.needs() {
            Needs::Input(s) if s == seat => ctl.input(&sim, &info),
            _ => TickInput::default(),
        };
        sim.tick(input, &mut ev);
        ctl.observe(&ev);
        for e in &ev {
            if let sim::SimEvent::Explosion { radius, .. } = *e
                && explosion_r.is_none()
            {
                explosion_r = Some(radius);
            }
        }
        if explosion_r.is_some() {
            break;
        }
    }
    assert_eq!(explosion_r, spell5.blast_radius);
}

/// QA3 R3: `retreat {"to": [x, y]}` targeting a coordinate inside solid ground searches up to
/// the surface first and explains accurately (never calls it "mid-air" or projects down through
/// the floor).
#[test]
fn retreat_to_inside_solid_terrain_snaps_up_to_surface() {
    let (mut sim, info) = duel("drowned_apothecary", 7, sim::WindPreset::Calm);
    let me = sim.turn().active_artificer.expect("w");
    let w = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == me)
        .expect("me");
    // 6 px down from standing centre puts the hitbox inside the solid floor under the deck.
    let (tx, ty) = (w.pos.x, w.pos.y + 6);
    let plan = TurnPlan::from_json(&format!(
        r#"[{{"cast": {{"wand": 1, "aim_deg": 90, "power": 0.15, "allow_self_blast": true, "retreat": {{"to": [{tx}, {ty}]}}}}}}]"#
    ))
    .expect("parses");
    let ctl = run_plan(&mut sim, &info, &plan);
    let note = ctl.reports()[0].note.clone().unwrap_or_default();
    assert!(
        note.contains("inside solid terrain") && note.contains("surface above it"),
        "expected buried-above note, got: {note:?}"
    );
    assert!(
        !note.contains("mid-air"),
        "buried target must not say mid-air: {note:?}"
    );
    let end = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == me)
        .expect("me");
    assert!(
        (end.pos.y - w.pos.y).abs() <= 4 && end.grounded,
        "should stay on upper surface near y={}, got {:?}",
        w.pos.y,
        end.pos
    );
}

/// QA3 R1: `move_to` crossing the Apothecary gap to the central platform (`[240, 160]`) lands
/// grounded and safe with zero fall damage (never returns `ok` while airborne with fall momentum).
#[test]
fn move_to_across_gap_lands_grounded_and_safe() {
    let (mut sim, info) = duel("drowned_apothecary", 11, sim::WindPreset::Calm);
    // Advance to W1's turn if W2 goes first.
    if sim.turn().active_artificer != Some(sim::ArtificerId(0)) {
        run_plan(
            &mut sim,
            &info,
            &TurnPlan {
                steps: vec![Step::EndTurn],
            },
        );
        to_action(&mut sim);
    }
    let me = sim.turn().active_artificer.expect("w");
    let hp0 = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == me)
        .unwrap()
        .hp;
    let plan = TurnPlan::from_json(
        r#"[{"move_to": {"x": 240, "y": 160, "max_ticks": 240}},
            {"cast": {"wand": 1, "aim_deg": 45, "power": 0.5, "retreat": "stay", "allow_self_blast": true}}]"#,
    )
    .expect("parses");
    let r = agent::rehearse(&sim, &info, sim.turn().active_seat.unwrap(), &plan.steps)
        .expect("rehearse");
    assert!(r.reports[0].ok, "move_to should succeed: {:?}", r.reports);
    let at_cast = r.sim.artificers().into_iter().find(|w| w.id == me).unwrap();
    assert!(
        at_cast.grounded,
        "move_to ok must end grounded, ended at {:?} vy {}",
        at_cast.pos, at_cast.vy
    );
    assert!(
        (at_cast.pos.x - 240).abs() <= 2 && (at_cast.pos.y - 160).abs() <= 10,
        "ended at {:?}",
        at_cast.pos
    );
    let ctl = run_plan(&mut sim, &info, &plan);
    assert!(ctl.reports()[0].ok, "{:?}", ctl.reports());
    let after = sim.artificers().into_iter().find(|w| w.id == me).unwrap();
    assert_eq!(
        after.hp, hp0,
        "no fall damage after move_to ok + cast (hp {hp0} -> {})",
        after.hp
    );
}

/// QA3 R5: `move_to` targeting under the gallows roof (`[248, 118]`) must NOT return `ok` when
/// it ends on top of the roof (> 10 px vertically from target); it must return PARTIAL.
#[test]
fn move_to_honours_vertical_tolerance_and_returns_partial_on_roof() {
    let (mut sim, info) = duel("gallows_bridges", 12, sim::WindPreset::Calm);
    let me = sim.turn().active_artificer.expect("w");
    let plan =
        TurnPlan::from_json(r#"[{"move_to": {"x": 248, "y": 118, "max_ticks": 240}}, "end_turn"]"#)
            .expect("parses");
    let ctl = run_plan(&mut sim, &info, &plan);
    let r = &ctl.reports()[0];
    let dy = (r.ended_at[1] - 118).abs();
    if dy > 10 {
        assert!(
            !r.ok && r.partial,
            "ended {dy} px off vertically (at {:?}), must be PARTIAL not ok: {r:?}",
            r.ended_at
        );
    } else {
        let w = sim.artificers().into_iter().find(|w| w.id == me).unwrap();
        assert!(r.ok && w.grounded, "{r:?}");
    }
}

//! Real recipes through the shared compiler, simulation, guide and snapshots.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, Px, Sim, SimEvent, Stroke, Tables,
    TickInput, TurnPhase, WindPreset, buttons,
};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}
const ME: ArtificerId = ArtificerId(0);
const W: usize = 320;
const H: usize = 160;
const FEET: usize = 119;
fn args(rail: &str, mode: MatchMode) -> MatchInit {
    let t = tables();
    let mut a = MatchInit::duel(413, &t);
    a.level = Level::flat(W as u16, H as u16);
    a.level.cells.fill(MatId::AIR);
    let rock = MatId(
        t.materials
            .iter()
            .position(|m| m.name == "Bedrock")
            .unwrap() as u8,
    );
    a.level.cells[W * (FEET + 1)..].fill(rock);
    a.level.spawns = vec![(44, FEET as u16), (269, FEET as u16)];
    a.config.mode = mode;
    a.config.wind = WindPreset::Calm;
    if mode == MatchMode::Sandbox {
        a.seats.truncate(1);
    }
    for seat in &mut a.seats {
        let b = &mut seat.spellbook;
        for spell in b.spells.iter_mut().chain(&mut b.ultimates) {
            spell.0.clear();
        }
        b.spells[0] = content::starter::recipe(&t, 0, rail).unwrap();
        b.spells[1] = content::starter::recipe(&t, 1, "ball").unwrap();
        assert!(sim::validate_spellbook(&t, b).is_ok());
    }
    a
}
fn wall(a: &mut MatchInit, x: usize) {
    let bedrock = a.level.cells[(FEET + 1) * W];
    for row in a.level.cells.chunks_mut(W) {
        row[x] = bedrock;
    }
}
fn sandbox(rail: &str) -> Sim {
    Sim::new(tables(), &args(rail, MatchMode::Sandbox)).unwrap()
}
fn start() -> TickInput {
    TickInput {
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..Default::default()
    }
}
fn stroke() -> Stroke {
    Stroke::from_slice(&[(44, 113), (81, 91), (127, 91), (158, 113)]).unwrap()
}
fn input(rail: &str) -> TickInput {
    if rail.starts_with("brush") {
        TickInput {
            act: Some(Act::CastStroke {
                slot: 0,
                stroke: stroke(),
            }),
            ..Default::default()
        }
    } else {
        start()
    }
}
fn step(s: &mut Sim, i: TickInput) -> Vec<SimEvent> {
    let mut e = Vec::new();
    if s.turn().phase == TurnPhase::Sandbox && s.is_live() {
        s.tick_multi(&[i, TickInput::default()], &mut e);
    } else {
        s.tick(i, &mut e);
    }
    s.check_actors().unwrap();
    e
}
fn idle(s: &mut Sim, n: usize) {
    for _ in 0..n {
        step(s, TickInput::default());
    }
}
fn cast(s: &mut Sim, i: TickInput) {
    let e = step(s, i);
    assert!(
        e.iter().any(|e| matches!(e, SimEvent::Cast { .. })),
        "no cast: {e:?}"
    );
}
fn pos(s: &Sim) -> Px {
    s.artificers().into_iter().find(|a| a.id == ME).unwrap().pos
}
fn resume(s: &mut Sim) -> Sim {
    let mut r = Sim::restore(s.tables().clone(), &s.snapshot()).unwrap();
    assert_eq!(s.state_hash(), r.state_hash());
    r
}

#[test]
fn all_five_carries_move_the_caster_and_restore_mid_motion() {
    for rail in [
        "ball straight carry",
        "line carry",
        "gas carry",
        "liquid:Water carry",
        "brush:Water carry",
    ] {
        let mut s = sandbox(rail);
        let origin = pos(&s);
        cast(&mut s, input(rail));
        idle(&mut s, 3);
        let mut r = resume(&mut s);
        for i in 4..28 {
            let p = pos(&s);
            if i == 9 {
                let moved = if rail.starts_with("gas") {
                    p.y < origin.y - 2
                } else if rail.starts_with("liquid") {
                    p.x < origin.x - 2
                } else {
                    p.x > origin.x + 15
                };
                assert!(moved, "{rail} stayed at {p:?}, started {origin:?}");
            }
            assert_eq!(
                step(&mut s, Default::default()),
                step(&mut r, Default::default())
            );
            assert_eq!(s.state_hash(), r.state_hash(), "{rail} tick {i}");
        }
    }
}

#[test]
fn fast_ride_dash_grapple_and_recoil_do_not_cross_a_wall() {
    for rail in [
        "ball straight carry range_up range_up range_up range_up range_up range_up range_up range_up range_up",
        "line carry force_up force_up force_up",
        "brush:Water carry",
        "liquid:Water carry force_up",
        "gas carry force_up",
    ] {
        let mut a = args(rail, MatchMode::Sandbox);
        wall(&mut a, 102);
        wall(&mut a, 25);
        let bedrock = a.level.cells[W * (FEET + 1)];
        a.level.cells[78 * W..79 * W].fill(bedrock);
        let mut s = Sim::new(tables(), &a).unwrap();
        cast(&mut s, input(rail));
        for _ in 0..52 {
            let p = pos(&s);
            assert!(
                (30..=98).contains(&p.x) && p.y >= 86,
                "{rail} leaked to {p:?}"
            );
            step(&mut s, Default::default());
        }
    }
}

#[test]
fn warp_on_each_carrier_uses_the_same_first_arrival_as_the_guide() {
    for rail in [
        "ball straight warp",
        "ball straight bounce warp",
        "line warp",
        "gas warp",
        "liquid:Water warp",
        "brush:Water warp",
    ] {
        let mut a = args(rail, MatchMode::Sandbox);
        wall(&mut a, 182);
        let mut s = Sim::new(tables(), &a).unwrap();
        let st = stroke();
        let guide = s
            .warp_guide(ME, 0, 0, 100, rail.starts_with("brush").then_some(&st))
            .unwrap();
        let dest = guide
            .centre
            .unwrap_or_else(|| panic!("no preview for {rail} {guide:?}"));
        assert!(dest.x > 115, "{rail} {:?}", dest);
        for tick in 0..55 {
            step(
                &mut s,
                if tick == 0 {
                    input(rail)
                } else {
                    TickInput::default()
                },
            );
            if let Some((_, actual, _)) = s.recent_warps().next() {
                assert_eq!(guide, actual, "{rail}");
                assert_eq!(dest, pos(&s), "{rail}");
                break;
            }
            assert!(tick < 54, "{rail} failed to warp");
        }
    }
}

/// Compare the same direction and real launch across static terrain,
/// including contact with a rival. Flight is free to change if the world
/// moves during the cast, which the next test covers separately.
#[test]
fn warp_guide_matches_the_first_ray_on_flat_ground_walls_and_occupied_landings() {
    for carrier in [
        "liquid:Water",
        "gas",
        "line",
        "ball",
        "ball straight",
        "ball sticky",
        "brush:Water",
    ] {
        for extra in [
            "",
            "phase_step",
            "range_up range_up",
            "split",
            "split split",
            "size_up size_up",
        ] {
            let rail = format!("{carrier} warp {extra}");
            for (case, aim) in [
                ("flat", 0),
                ("wall", 0),
                ("rival", 0),
                ("edge", 32768),
                ("floor", 61440),
                ("feet", 50176),
                ("roof", 12288),
                ("up", 8192),
                ("shallow up", 1024),
                ("shallow down", 64512),
            ] {
                let mut a = args(&rail, MatchMode::Live);
                if case == "wall" {
                    wall(&mut a, 110);
                } else if case == "rival" {
                    a.level.spawns[1].0 = 100;
                }
                let mut s = Sim::new(tables(), &a).unwrap();
                let guide = s.warp_guide(ME, 0, aim, 100, None).unwrap();
                if case == "rival" && carrier == "liquid:Water" && !extra.contains("split") {
                    assert!(guide.centre.is_none(), "{rail} {guide:?}");
                }
                cast(&mut s, TickInput { aim, ..start() });
                for tick in 1..=120 {
                    if let Some((_, actual, _)) = s.recent_warps().next() {
                        assert_eq!(guide, actual, "{rail} {case} at {tick}");
                        break;
                    }
                    assert!(tick < 120, "missing Warp for {rail} {case}");
                    if tick == 5 {
                        s = resume(&mut s);
                    }
                    step(&mut s, TickInput::default());
                }
            }
        }
    }
}

#[test]
fn a_player_can_move_clear_of_a_warp_jet_before_it_finishes() {
    let mut a = args("liquid:Water warp", MatchMode::Live);
    a.level.spawns[1].0 = 85;
    let mut s = Sim::new(tables(), &a).unwrap();
    let blocked = s.warp_guide(ME, 0, 0, 100, None).unwrap();
    assert!(blocked.centre.is_none());
    let hp = s.artificers()[1].hp;
    cast(&mut s, start());
    for tick in 1..60 {
        let mut opponent = TickInput::default();
        if tick >= 22 {
            assert!(
                s.artificers()[1].hp < hp,
                "the jet must hit before the rival moves"
            );
            opponent.buttons = buttons::HOVER;
        }
        s.tick_multi(&[TickInput::default(), opponent], &mut Vec::new());
        if let Some((_, actual, _)) = s.recent_warps().next() {
            assert!(actual.target.x > blocked.target.x);
            assert_eq!(actual.centre, Some(pos(&s)));
            return;
        }
    }
    panic!("jet never resolved");
}

#[test]
fn warp_on_a_companion_or_trigger_follows_its_own_emission() {
    // Compare the preview against actual release events on a static floor.
    // Only the first Brush follows the freehand stroke. Its companion and
    // later Brushes follow the direction supplied to that emission.
    for rail in [
        "brush:Water brush:Water warp",
        "brush:Water brush:Water warp split",
        "brush:Water on_impact line warp",
        "line on_impact ball warp",
        "line phase_step on_impact brush:Water warp",
        "line on_impact line on_impact ball warp",
        "line airburst ball warp",
        "line short_fuse ball warp",
        "line pulse ball warp",
        "ball pulse ball warp",
        "ball straight short_fuse line warp",
        "ball short_fuse line warp",
        "ball bounce timed_fuse line warp",
        "ball sticky timed_fuse line warp",
        "ball duration_up duration_up short_fuse line warp",
        "ball airburst ball warp",
        "ball bounce on_bounce ball warp",
        "ball on_impact line warp",
        "gas on_impact line warp",
        "gas pulse line warp",
        "liquid:Water on_impact line warp",
        "liquid:Water short_fuse line warp",
        "liquid:Water pulse line warp",
    ] {
        let mut s = sandbox(rail);
        let st = stroke();
        let before = s.state_hash();
        let guide = s.warp_guide(ME, 0, 0, 100, rail.starts_with("brush").then_some(&st));
        assert_eq!(s.state_hash(), before, "{rail} preview edited the match");
        cast(&mut s, input(rail));
        let mut landed = false;
        for _ in 0..700 {
            if let Some((_, actual, _)) = s.recent_warps().next() {
                assert_eq!(guide, Some(actual), "{rail}");
                landed = true;
                break;
            }
            step(&mut s, TickInput::default());
        }
        assert!(landed, "{rail} never reached a landing decision");
    }
    // A future player's position or a drifting cloud is unknowable. Never
    // draw a guaranteed destination at the original trigger position.
    for rail in [
        "gas on_expire line warp",
        "ball when_near line warp",
        "line when_near ball warp",
    ] {
        let s = sandbox(rail);
        assert_eq!(s.warp_guide(ME, 0, 0, 100, None), None, "{rail}");
    }
}

#[test]
fn a_plume_can_deflect_a_warp_ball_and_the_flying_marker_follows_it() {
    let mut s = sandbox("gas on_impact ball warp");
    let aim = 4096;
    let opening = s.warp_guide(ME, 0, aim, 100, None).unwrap();
    assert_eq!(s.flying_warp_guide(ME), None);
    cast(&mut s, TickInput { aim, ..start() });
    let mut last = None;
    for _ in 0..120 {
        if let Some((_, actual, _)) = s.recent_warps().next() {
            assert_ne!(actual, opening, "the gas must change this flight");
            assert_eq!(
                Some(actual),
                last,
                "refresh from the last airborne position"
            );
            assert_eq!(s.flying_warp_guide(ME), None);
            return;
        }
        let before = s.state_hash();
        last = s.flying_warp_guide(ME);
        assert_eq!(s.state_hash(), before);
        step(&mut s, TickInput::default());
    }
    panic!("the Ball did not arrive");
}

/// Every deterministic release on the five emitter shapes plus a rebounding
/// Ball. Exercise both sides of the caster, shallow and high arcs, the map
/// border and a downward shot beside the caster's feet.
#[test]
fn warp_guide_tracks_arrival_across_angles_and_trigger_directions() {
    let mut landings = 0;
    let mut never_released = 0;
    for from in [
        "brush:Water",
        "gas",
        "liquid:Water",
        "line",
        "ball",
        "ball bounce",
    ] {
        for release in [
            "on_impact",
            "on_bounce",
            "airburst",
            "short_fuse",
            "timed_fuse",
            "pulse",
        ] {
            for to in ["ball", "line", "gas", "brush:Water", "liquid:Water"] {
                let rail = format!("{from} {release} {to} warp");
                for aim in [0, 512, 4096, 6144, 24576, 32768, 49152, 63488] {
                    let mut s = sandbox(&rail);
                    let drawn = stroke();
                    let mut expected =
                        s.warp_guide(ME, 0, aim, 100, from.starts_with("brush").then_some(&drawn));
                    cast(
                        &mut s,
                        TickInput {
                            aim,
                            ..input(&rail)
                        },
                    );
                    let mut actual = None;
                    for _ in 0..260 {
                        if let Some((_, at, _)) = s.recent_warps().next() {
                            actual = Some(at);
                            break;
                        }
                        if s.bodies().is_empty() {
                            break;
                        }
                        // After release the live Ball can be steered by its parent plume.
                        if let Some(updated) = s.flying_warp_guide(ME) {
                            expected = Some(updated);
                        }
                        step(&mut s, TickInput::default());
                    }
                    assert_eq!(expected, actual, "{rail}, aim {aim}");
                    if actual.is_some() {
                        landings += 1;
                    } else {
                        assert!(s.bodies().is_empty(), "{rail}, aim {aim} still in flight");
                        never_released += 1;
                    }
                }
            }
        }
    }
    assert!(landings > 0 && never_released > 0);
    eprintln!(
        "Warp comparison checked {landings} arrivals and {never_released} shots without a release."
    );
}

#[test]
fn occupied_and_off_map_warps_fail_in_preview_and_in_play() {
    for reason in ["occupied", "edge"] {
        let mut a = args(
            if reason == "edge" {
                "line warp range_up range_up range_up range_up range_up range_up range_up range_up range_up"
            } else {
                "line warp"
            },
            MatchMode::Live,
        );
        if reason == "occupied" {
            a.level.spawns[1].0 = 149;
        }
        let mut s = Sim::new(tables(), &a).unwrap();
        let before = pos(&s);
        let landing = s.warp_guide(ME, 0, 0, 100, None).unwrap();
        assert!(landing.centre.is_none(), "{reason} {landing:?}");
        cast(&mut s, start());
        assert_eq!(pos(&s), before);
        assert_eq!(s.recent_warps().next().unwrap().1, landing);
        assert_eq!(s.artificers()[1].pos.x, i32::from(a.level.spawns[1].0));
    }
}

/// Feedback #bbad1d24. A Warp that ends in the air, under a ceiling, in lava or in a well used to
/// do nothing.
#[test]
fn a_warp_with_no_clean_ground_beside_it_moves_the_caster_there_and_they_fall() {
    let lava = MatId(
        tables()
            .materials
            .iter()
            .position(|m| m.name == "Lava")
            .unwrap() as u8,
    );
    let stroke = Stroke::from_slice(&[(40, 60), (110, 60)]).unwrap();
    for carrier in [
        "line",
        "ball straight",
        "gas",
        "liquid:Water",
        "brush:Water",
    ] {
        for place in ["air", "ceiling", "lava"] {
            let mut a = args(&format!("{carrier} warp"), MatchMode::Sandbox);
            let rows = a.level.cells.chunks_mut(W).enumerate();
            let stone = rows.map(|(_, r)| r).nth(FEET + 1).unwrap()[0];
            for (y, row) in a.level.cells.chunks_mut(W).enumerate() {
                // The caster stands on a ledge, and the ground is far below, under lava.
                if y > FEET {
                    row[70..316].fill(MatId::AIR);
                }
                if y >= 150 {
                    row.fill(stone);
                }
                if place == "ceiling" && y < 40 {
                    row.fill(stone);
                }
                if place == "lava" && (60..150).contains(&y) {
                    row[100..316].fill(lava);
                }
                // A Ball needs something to hit in mid-air.
                row[200] = stone;
            }
            let up = place == "ceiling" && !carrier.starts_with("brush");
            let aim = if up { 6000 } else { 0 };
            let mut s = Sim::new(tables(), &a).unwrap();
            let from = pos(&s);
            let drawn = carrier.starts_with("brush").then_some(&stroke);
            let guide = s.warp_guide(ME, 0, aim, 100, drawn).unwrap();
            let Some(there) = guide.centre else {
                panic!("{carrier} {place}: {guide:?}");
            };
            let act = drawn.map_or(start().act.unwrap(), |s| Act::CastStroke {
                slot: 0,
                stroke: *s,
            });
            let input = TickInput {
                aim,
                act: Some(act),
                ..Default::default()
            };
            cast(&mut s, input);
            let mut landed = None;
            for _ in 0..240 {
                if let Some((_, l, _)) = s.recent_warps().next() {
                    landed = Some(l);
                    break;
                }
                step(&mut s, TickInput::default());
            }
            let landed = landed.unwrap_or_else(|| panic!("{carrier} {place} never arrived"));
            // Moving lava may stop a jet elsewhere than the guide of a still world foresaw.
            if place != "lava" {
                assert_eq!(landed, guide, "{carrier} {place}");
                assert_eq!(landed.centre, Some(there));
            }
            let at = landed.centre.unwrap();
            assert!((at.x - from.x).abs() > 20, "{carrier} {place}: {at:?}");
            assert_eq!(pos(&s), at, "{carrier} {place}");
            assert!(!s.artificers()[0].grounded, "{carrier} {place}");
            // Lava is thick, and turns to stone under a spell of Water.
            if place != "lava" {
                idle(&mut s, 12);
                let now = &s.artificers()[0];
                assert!(
                    !now.alive || now.pos.y > at.y,
                    "{carrier} {place}: it falls"
                );
            }
        }
    }
}

/// Clean ground right beside the end still wins over the air, and over lava.
#[test]
fn a_warp_prefers_clean_ground_beside_its_end() {
    let s = sandbox("line warp");
    let guide = s.warp_guide(ME, 0, 0, 100, None).unwrap();
    let at = guide.centre.unwrap();
    assert_eq!(at.y + 7, FEET as i32 + 1, "{guide:?}");
}

#[test]
fn warp_then_gas_carry_lifts_at_the_remote_impact_only() {
    for warp in [true, false] {
        let rail = if warp {
            "ball straight warp on_impact gas carry"
        } else {
            "ball straight on_impact gas carry"
        };
        let mut a = args(rail, MatchMode::Sandbox);
        // Place it farther away than the 116-pixel plume can reach.
        // At 160 the reflected jet reaches the original casting spot.
        wall(&mut a, 220);
        let mut s = Sim::new(tables(), &a).unwrap();
        let origin = pos(&s);
        cast(&mut s, start());
        idle(&mut s, 35);
        let p = pos(&s);
        if warp {
            assert!(
                p.x > 190 && p.y < origin.y - 1,
                "expected a remote updraft at {p:?}"
            );
        } else {
            let mut control = args("ball straight on_impact gas", MatchMode::Sandbox);
            wall(&mut control, 220);
            let mut baseline = Sim::new(tables(), &control).unwrap();
            cast(&mut baseline, start());
            idle(&mut baseline, 35);
            assert!(s.body_adornments().all(|b| b.carry_from.is_none()));
            assert_eq!(
                p,
                pos(&baseline),
                "a remote cloud may not apply Carry across the map"
            );
        }
    }
}

#[test]
fn hover_or_recasting_breaks_a_pending_link_without_removing_the_shot() {
    for cancel in [
        TickInput {
            buttons: buttons::HOVER,
            ..Default::default()
        },
        TickInput {
            act: Some(Act::Cast { slot: 1, power: 35 }),
            ..Default::default()
        },
    ] {
        let mut a = args("ball straight warp", MatchMode::Sandbox);
        wall(&mut a, 170);
        let mut s = Sim::new(tables(), &a).unwrap();
        cast(&mut s, start());
        step(&mut s, cancel);
        let mut r = resume(&mut s);
        let mut hit = false;
        for _ in 0..25 {
            let e = step(&mut r, Default::default());
            hit |= e
                .iter()
                .any(|e| matches!(e,SimEvent::Impact{at,..} if at.x==170));
        }
        assert!(hit && pos(&r).x < 80 && r.recent_warps().next().is_none());
    }
}

#[test]
fn a_tether_does_not_buy_extra_turn_time_or_hover() {
    for rail in [
        "line carry",
        "line warp",
        "ball straight carry",
        "gas carry",
        "liquid:Water carry",
        "brush:Water carry",
    ] {
        let mut a = args(rail, MatchMode::Duel);
        a.config.phase_ticks = sim::PhaseTicks {
            intro: 1,
            action: Some(220),
            retreat: 3,
            chaos_min: 1,
            chaos_cap: 54,
            resolve: 1,
        };
        let mut s = Sim::new(tables(), &a).unwrap();
        idle(&mut s, 1);
        assert_eq!(s.turn().phase, TurnPhase::Action);
        // Past the jump, which burns nothing.
        for _ in 0..65 {
            step(
                &mut s,
                TickInput {
                    buttons: buttons::HOVER,
                    ..Default::default()
                },
            );
        }
        idle(&mut s, 120);
        let mut plain = s.clone();
        cast(
            &mut plain,
            TickInput {
                act: Some(Act::Cast {
                    slot: 1,
                    power: 100,
                }),
                ..Default::default()
            },
        );
        cast(&mut s, input(rail));
        assert_eq!(s.turn().phase, TurnPhase::Retreat);
        // The casting tick is already the first retreat tick.
        let mut retreat = 1;
        let caster = s.turn().active_artificer.unwrap();
        let fuel = |sim: &Sim| {
            sim.artificers()
                .iter()
                .find(|w| w.id == caster)
                .unwrap()
                .hover
        };
        let reserve = fuel(&s);
        assert!(reserve > 0 && reserve < 100);
        assert_eq!(reserve, fuel(&plain));
        for _ in 0..61 {
            if s.turn().phase == TurnPhase::Retreat {
                retreat += 1;
            }
            if s.turn().turn != 0 {
                break;
            }
            step(&mut s, Default::default());
        }
        assert_eq!(retreat, 3, "{rail}");
        assert!(fuel(&s) <= reserve, "{rail} awarded hover");
        assert_eq!(s.turn().turn, 1, "{rail}");
    }
}

#[test]
fn split_steers_one_ray_and_a_late_fuse_cannot_move_a_new_life() {
    let mut split = sandbox("ball straight split split carry");
    // All three rays need room for the rider to clear the floor.
    cast(
        &mut split,
        TickInput {
            aim: 8192,
            ..start()
        },
    );
    let tips: Vec<_> = split.body_adornments().collect();
    assert_eq!(tips.len(), 3);
    assert!(tips[0].carry_from.is_some());
    assert_eq!(tips.iter().filter(|t| t.carry_from.is_some()).count(), 1);
    assert_eq!(pos(&split), tips[0].at);
    for pick in [false, true] {
        check_late_fuse_after_respawn(pick);
    }
}

fn check_late_fuse_after_respawn(pick: bool) {
    // A remote trap outlives the caster. A respawned Artificer uses the
    // same seat and ID but has no connection to the old movement link.
    let mut a = args(
        "line duration_up duration_up timed_fuse line warp",
        MatchMode::Live,
    );
    for row in a.level.cells.chunks_mut(W) {
        row[..39].fill(MatId::AIR);
    }
    let mut world = Sim::new(tables(), &a).unwrap();
    cast(&mut world, start());
    let mut down = false;
    let mut respawned = false;
    let mut second_line = false;
    let mut picked = false;
    for tick in 1..710 {
        let mut events = vec![];
        let buttons = if !down { buttons::LEFT } else { 0 };
        let act = if pick && !picked && world.live_pick_open(ME) {
            world = resume(&mut world);
            Some(Act::Respawn {
                x: 98,
                y: FEET as u16,
            })
        } else {
            None
        };
        world.tick_multi(
            &[
                TickInput {
                    buttons,
                    act,
                    ..Default::default()
                },
                TickInput::default(),
            ],
            &mut events,
        );
        if act.is_some() {
            assert_eq!(world.live_life(ME).unwrap().shield, sim::SPAWN_SHIELD_TICKS);
            assert_eq!(pos(&world).x, 98, "the picked spot must win");
            picked = true;
        }
        down |= !world.artificers()[0].alive;
        respawned |= down && world.artificers()[0].alive;
        if tick == 100 {
            world = resume(&mut world);
        }
        second_line |= events
            .iter()
            .any(|e| matches!(e, SimEvent::BodySpawned { .. }));
        assert!(
            world.recent_warps().next().is_none(),
            "old payload moved a new life on tick {tick}"
        );
    }
    assert_eq!(picked, pick);
    assert!(
        down && respawned && second_line,
        "down {down} respawn {respawned} payload {second_line}"
    );
}

#[test]
fn each_carry_has_one_price_and_unspent_gas_force_reactivates() {
    let t = tables();
    let both = content::starter::recipe(&t, 0, "line carry gas carry force_up").unwrap();
    assert_eq!(
        &sim::rune_activity(&t, &both.0)[..5],
        &[true, true, true, false, false]
    );
    let linked =
        content::starter::recipe(&t, 0, "line carry on_impact gas carry force_up").unwrap();
    assert_eq!(&sim::rune_activity(&t, &linked.0)[..6], &[true; 6]);
    for base in ["ball", "line", "brush:Water", "gas", "liquid:Water"] {
        let price = |tail: &str| {
            sim::spell_points(
                &t,
                &content::starter::recipe(&t, 0, &format!("{base} {tail}"))
                    .unwrap()
                    .0,
            )
        };
        assert_eq!(price("carry"), price("") + 4);
        assert_eq!(price("warp"), price("") + 3);
        assert_eq!(price("carry carry"), price("carry"));
        assert_eq!(price("warp warp"), price("warp"));
        if matches!(base, "gas" | "brush:Water") {
            assert_eq!(price("force_up"), price(""));
            assert_eq!(price("carry force_up"), price("carry") + 2);
        }
    }
}

#[test]
fn a_rocket_jump_is_the_existing_blast_with_more_force() {
    let speed = |rail| {
        let mut s = sandbox(rail);
        let mut input = start();
        input.aim = (197_u32 * 65536 / 360) as u16;
        input.act = Some(Act::Cast { slot: 0, power: 62 });
        let mut fastest = 0;
        for i in 0..12 {
            let events = step(&mut s, if i == 0 { input } else { TickInput::default() });
            if events
                .iter()
                .any(|e| matches!(e, SimEvent::Explosion { .. }))
            {
                let a = s.artificers()[0];
                assert!(a.vy < 0);
                fastest = i64::from(a.vx).pow(2) + i64::from(a.vy).pow(2);
            }
        }
        fastest
    };
    let base = speed("ball explosive");
    assert!(base > 0);
    assert!(speed("ball explosive force_up force_up") > base);
}

#[test]
fn leaving_a_seat_removes_its_tether_immediately() {
    let mut sim = Sim::new(tables(), &args("line carry", MatchMode::Live)).unwrap();
    cast(&mut sim, start());
    assert_eq!(sim.carry_links().count(), 1);
    sim.remove_seat(sim::SeatId(0));
    assert_eq!(sim.carry_links().count(), 0);
    assert_eq!(resume(&mut sim).carry_links().count(), 0);
}

#[test]
fn a_warp_waiting_for_a_charge_cannot_hold_chaos_open() {
    let world = |rail: &str| {
        let mut a = args(rail, MatchMode::Duel);
        wall(&mut a, 89);
        wall(&mut a, 300);
        a.config.phase_ticks = sim::PhaseTicks {
            intro: 1,
            action: Some(20),
            retreat: 4,
            chaos_min: 3,
            chaos_cap: 90,
            resolve: 1,
        };
        let mut s = Sim::new(tables(), &a).unwrap();
        idle(&mut s, 1);
        cast(&mut s, start());
        s
    };
    let mut linked = world("ball straight sticky duration_up timed_fuse line warp");
    let mut plain = world("ball straight sticky duration_up timed_fuse line");
    for _ in 0..24 {
        assert_eq!(linked.turn(), plain.turn());
        if linked.turn().turn > 0 {
            break;
        }
        step(&mut linked, Default::default());
        step(&mut plain, Default::default());
    }
    assert_eq!(linked.turn().turn, 1);
    assert!(linked.pending_fuses().next().is_some());
}

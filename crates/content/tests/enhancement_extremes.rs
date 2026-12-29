//! Exercise purchased extremes through real casts, including paused,
//! restored and multiplayer worlds.
use sim::{
    Act, ArtificerId, Calamity, Level, MatId, MatchInit, MatchMode, PhaseTicks, Sim, SimEvent,
    Spellbook, SuddenDeath, Tables, TickInput, TurnPhase, WindPreset, buttons,
};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}
fn book(t: &Tables, rail: &str) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    for r in book.spells.iter_mut().chain(&mut book.ultimates) {
        r.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, rail).unwrap();
    sim::validate_spellbook(t, &book).unwrap();
    book
}
fn init(t: &Tables, mode: MatchMode, spell: &str) -> MatchInit {
    let mut init = MatchInit::duel(530106, t);
    init.config.mode = mode;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(192, 120);
    init.level.spawns = vec![(27, 86), (166, 86)];
    let bedrock = MatId(
        t.materials
            .iter()
            .position(|m| m.name == "Bedrock")
            .unwrap() as u8,
    );
    init.level.cells[87 * 192..88 * 192].fill(bedrock);
    if mode == MatchMode::Sandbox {
        init.seats.truncate(1);
    }
    for seat in &mut init.seats {
        seat.spellbook = book(t, spell);
    }
    init
}
fn fire(slot: u8) -> TickInput {
    TickInput {
        act: Some(Act::Cast { slot, power: 100 }),
        ..Default::default()
    }
}
fn restore(s: &mut Sim) -> Sim {
    let bytes = s.snapshot();
    let (w, h) = s.size();
    assert!(bytes.len() <= usize::from(w) * usize::from(h) * 4 + 256 * 1024);
    let mut copy = Sim::restore(s.tables().clone(), &bytes).unwrap();
    assert_eq!(copy.state_hash(), s.state_hash());
    copy
}

#[test]
fn one_hundred_size_levels_deposit_every_purchased_water_cell_beside_a_wall() {
    let mut t = tables();
    for m in &mut Arc::make_mut(&mut t).modules {
        if m.id == "size_up" {
            m.pts = 0;
        }
    }
    let mut a = init(
        &t,
        MatchMode::Sandbox,
        &format!("ball straight element:Water {}", "size_up ".repeat(100)),
    );
    let water = MatId(t.materials.iter().position(|m| m.name == "Water").unwrap() as u8);
    let bed = a.level.cells[192 * 87];
    for row in a.level.cells.chunks_mut(192) {
        row[120..].fill(bed);
    }
    let mut s = Sim::new(t, &a).unwrap();
    let mut ev = Vec::new();
    for tick in 0..16 {
        ev.clear();
        s.tick(
            if tick == 0 {
                fire(0)
            } else {
                TickInput::default()
            },
            &mut ev,
        );
        if ev.iter().any(|e| matches!(e, SimEvent::Impact { .. })) {
            break;
        }
    }
    assert_eq!(s.cells().iter().filter(|c| c.mat == water).count(), 1_344);
    restore(&mut s);
}

#[test]
fn full_budget_ball_hits_a_single_cell_wall_before_the_first_frame_ends() {
    let t = tables();
    let recipe = format!("ball {}", "range_up ".repeat(98));
    let mut args = init(&t, MatchMode::Sandbox, &recipe);
    assert_eq!(sim::book_points(&t, &args.seats[0].spellbook), 100);
    let speed = sim::emitter_stats(&t, &args.seats[0].spellbook.spells[0].0, 0)
        .unwrap()
        .speed;
    assert!(speed > 175 * sim::FX_ONE);
    for y in 1..87 {
        args.level.cells[192 * y + 138] = MatId(1);
    }
    let mut s = Sim::new(t, &args).unwrap();
    let mut prediction = sim::ShotPreview::default();
    let mut guide = sim::ShotPreview::default();
    s.preview_shot(ArtificerId(0), 0, 0, 100, 20, &mut prediction)
        .unwrap();
    s.preview_guide(ArtificerId(0), 0, 0, 100, 20, &mut guide)
        .unwrap();
    assert_eq!(prediction.impact, guide.impact);
    let hit = prediction.impact.unwrap();
    // The guide ends at the last free (detonation) cell. The impact
    // event and tracer land on the adjoining blocking cell itself.
    assert_eq!((hit.tick, hit.at.x), (1, 137));
    assert_eq!(hit.hit, sim::PreviewHit::Terrain(MatId(1)));
    let wall = sim::Px {
        x: 138,
        y: hit.at.y,
    };
    assert_eq!(guide.path.last(), prediction.path.last());
    assert!(guide.path.len() > 15);
    assert!(
        guide
            .path
            .windows(2)
            .all(|pair| pair[0].x.abs_diff(pair[1].x) <= 5)
    );
    let mut events = vec![];
    s.tick(fire(0), &mut events);
    assert!(
        events
            .iter()
            .any(|e| matches!(e,SimEvent::Impact {at,..} if *at == wall))
    );
    let wake = s.recent_ball_traces().next().unwrap();
    assert!(wake.launch && wake.contact && wake.to == wall);
    let mut copy = restore(&mut s);
    assert!(copy.recent_ball_traces().next().is_none());
    for _ in 0..30 {
        s.tick(Default::default(), &mut events);
        copy.tick(Default::default(), &mut vec![]);
    }
    assert!(s.recent_ball_traces().next().is_none());
    assert_eq!(s.state_hash(), copy.state_hash());
}

#[test]
fn split_ricochets_at_extreme_speed_survive_each_swept_contact_and_restore() {
    let t = tables();
    let recipe = format!(
        "ball straight split split bounce bounce bounce {}",
        "range_up ".repeat(86)
    );
    let mut args = init(&t, MatchMode::Sandbox, &recipe);
    args.level = Level::flat(512, 288);
    args.level.spawns = vec![(210, 179)];
    for y in 0..288 {
        for x in [30, 480] {
            args.level.cells[y * 512 + x] = MatId(1);
        }
    }
    let mut s = Sim::new(t, &args).unwrap();
    let mut events = vec![];
    let mut contact = false;
    for i in 0..9 {
        events.clear();
        s.tick(
            if i == 0 {
                fire(0)
            } else {
                TickInput::default()
            },
            &mut events,
        );
        for b in s.bodies() {
            assert!((31..480).contains(&b.pos.x));
        }
        contact |= s.recent_ball_traces().any(|l| l.contact);
        s = restore(&mut s);
    }
    assert!(contact);
}

#[test]
fn scaling_the_lab_walk_does_not_accelerate_practice_or_the_world_clock() {
    let t = tables();
    let args = init(&t, MatchMode::Sandbox, "ball");
    let mut lab = Sim::new_lab(t.clone(), &args).unwrap();
    let mut practice = Sim::new_open_sandbox(t, &args).unwrap();
    let first = lab.artificers()[0].pos;
    let right = TickInput {
        buttons: buttons::RIGHT,
        ..Default::default()
    };
    for i in 0..45 {
        lab.tick(right, &mut vec![]);
        practice.tick(right, &mut vec![]);
        if i == 15 {
            lab = restore(&mut lab);
            practice = restore(&mut practice);
        }
    }
    assert!(lab.is_lab() && !practice.is_lab());
    assert_eq!(lab.tick_count(), practice.tick_count());
    assert_eq!(practice.artificers()[0].pos.x - first.x, 45);
    assert_eq!(lab.artificers()[0].pos.x - first.x, 90);
    assert_eq!(lab.artificers()[0].pos.y, practice.artificers()[0].pos.y);
}

/// Stress the combined limits at once. The workshop normally spends the
/// budget on just one of these effects. Keep the wire and snapshot checks
/// intact, varying only the private tariff in these fixtures.
fn endurance(mode: MatchMode, well: bool) {
    let mut t = tables();
    let recipe = if well {
        for m in &mut Arc::make_mut(&mut t).modules {
            if matches!(m.id.as_str(), "size_up" | "force_up") {
                m.pts = 0;
            }
        }
        format!(
            "line black_hole {}{}{}",
            "size_up ".repeat(62),
            "force_up ".repeat(45),
            "duration_up ".repeat(39)
        )
    } else {
        format!("gas {}", "duration_up ".repeat(48))
    };
    let mut args = init(&t, mode, &recipe);
    args.config.phase_ticks = PhaseTicks {
        intro: 1,
        action: Some(5),
        retreat: 2,
        chaos_min: 1,
        chaos_cap: 60,
        resolve: 1,
    };
    args.config.sudden_death = SuddenDeath {
        calamity: Some(Calamity::LavaTide),
        start_round: 2,
    };
    args.config.round_limit = 10;
    let mut s = Sim::new(t, &args).unwrap();
    let mut planted = false;
    let mut answered = false;
    let mut seen_sd = false;
    let mut visible = false;
    let mut events = Vec::new();
    for i in 0..if mode == MatchMode::Live {
        22_000
    } else {
        8_000
    } {
        let turn = s.turn();
        if turn.outcome.is_some() {
            break;
        }
        events.clear();
        if mode == MatchMode::Live {
            let mut inputs = [TickInput::default(); 2];
            if i == 0 {
                inputs[0] = fire(0);
            }
            if i == 70 {
                inputs[1] = fire(1);
            }
            s.tick_multi(&inputs, &mut events);
        } else {
            let action = if turn.phase != TurnPhase::Action {
                TickInput::default()
            } else if !planted {
                fire(0)
            } else if !answered && turn.turn > 0 {
                fire(1)
            } else {
                TickInput::default()
            };
            s.tick(action, &mut events);
        }
        for e in &events {
            match e {
                SimEvent::Cast { slot: 0, .. } => planted = true,
                SimEvent::Cast { slot: 1, .. } => answered = true,
                SimEvent::SuddenDeath { .. } => seen_sd = true,
                _ => {}
            }
        }
        if planted && !visible {
            if well {
                let Some(f) = s.active_phenomena().next() else {
                    continue;
                };
                assert_eq!(f.vortex_radius, sim::enhancement::WORLD_SPAN);
                let actor = s.artificers()[0].id;
                let feet = (f.at.y + i32::from(sim::ARTIFICER_H) / 2 - 1) as u16;
                assert!(!s.respawn_ok(actor, f.at.x as u16, feet));
                let (x, y) = s.respawn_fallback(actor);
                let dx = i32::from(x) - f.at.x;
                let dy = i32::from(y) - i32::from(sim::ARTIFICER_H) / 2 + 1 - f.at.y;
                assert!(dx * dx + dy * dy > i32::from(sim::ARTIFICER_H).pow(2));
                visible = true;
            } else {
                visible = s
                    .gas_snapshot()
                    .is_some_and(|g| g.neutral.iter().any(|d| *d > 0));
            }
            if visible {
                s = restore(&mut s);
            }
        }
    }
    assert!(
        planted && visible && answered,
        "cast {planted}, field {visible}, other player cast {answered}"
    );
    assert!(
        seen_sd && s.turn().outcome.is_some(),
        "{mode:?} well={well} {:?}",
        s.turn()
    );
}

#[test]
fn wide_strong_well_allows_turns_respawns_and_sudden_death() {
    for mode in [MatchMode::Duel, MatchMode::Live] {
        endurance(mode, true);
    }
}
#[test]
fn long_cloud_allows_turns_and_sudden_death() {
    for mode in [MatchMode::Duel, MatchMode::Live] {
        endurance(mode, false);
    }
}

// Use the same real map, loadout, Swift and hover inputs in each pair.
// Setting an unusually high HP pool keeps ordinary contact from ending
// the match before we reach the ceiling and exercises percentage damage.
#[derive(Clone, Copy, Debug)]
enum TideLoad {
    Well,
    Cloud,
    Charge,
}

fn burn_with_effect(mode: MatchMode, effect: TideLoad, enabled: bool) {
    let mut t = tables();
    let recipe = match effect {
        TideLoad::Well => {
            // As in endurance(), fit maximum range and force alongside a
            // long Duration in the same book by changing only fixture prices.
            for m in &mut Arc::make_mut(&mut t).modules {
                if matches!(m.id.as_str(), "size_up" | "force_up") {
                    m.pts = 0;
                }
            }
            format!(
                "line black_hole {}{}{}",
                "size_up ".repeat(62),
                "force_up ".repeat(45),
                "duration_up ".repeat(39)
            )
        }
        TideLoad::Cloud => format!("gas {}", "duration_up ".repeat(48)),
        TideLoad::Charge => format!("ball sticky {}timed_fuse line", "duration_up ".repeat(43)),
    };
    let mut args = init(&t, mode, &recipe);
    // Model an immediately drained arena. A solid shelf keeps the players
    // in place and air leaves room for the cloud and the charge to exist.
    // live_full_tide.rs separately exercises real moving lava on Gallows.
    for c in &mut Arc::make_mut(&mut t).calamities {
        if let sim::tables::CalamityProps::LavaTide { mat, .. } = c {
            *mat = MatId::AIR;
        }
    }
    let cleanse = t
        .utilities
        .iter()
        .position(|u| u.id == "cleanse_splash")
        .unwrap() as u8;
    for seat in &mut args.seats {
        seat.spellbook.swift = sim::UtilityId(cleanse);
    }
    args.config.hp = 60_000;
    args.config.phase_ticks = PhaseTicks {
        intro: 1,
        action: Some(6),
        retreat: 1,
        chaos_min: 1,
        chaos_cap: 8,
        resolve: 1,
    };
    args.config.round_limit = 100;
    args.config.sudden_death = SuddenDeath {
        calamity: enabled.then_some(Calamity::LavaTide),
        start_round: 1,
    };
    let mut game = Sim::new(t, &args).unwrap();
    let mut events = Vec::new();
    let live = mode == MatchMode::Live;
    // With only 120 rows the final rise is the 15th live step or
    // the ninth turn-based step. The OFF control reaches the same horizon.
    let start = if live {
        5_400 + 14 * 180 + 30 + 1
    } else {
        2 * (1 + 8) + 1
    };
    let mut moves = 0;
    while !game.full_lava_tide()
        && (if live {
            game.tick_count() < start
        } else {
            game.turn().turn < start
        })
    {
        assert!(game.turn().outcome.is_none());
        events.clear();
        let input = if game.turn().phase == TurnPhase::Action {
            TickInput {
                act: Some(Act::EndTurn),
                ..Default::default()
            }
        } else {
            TickInput::default()
        };
        game.tick(input, &mut events);
        moves += 1;
        assert!(moves < 10_000);
    }
    assert_eq!(game.full_lava_tide(), enabled);
    let at = game.tick_count();
    let turn = game.turn().turn;
    if enabled && live {
        assert_eq!(start, at);
    }
    let limit = if live { 46 * 60 } else { 4 * 60 + 1 + 8 + 1 };
    let mut cast = false;
    let mut saw = false;
    let mut cleansed = false;
    let mut pulses = 0;
    let mut copy = None;
    while game.turn().outcome.is_none() && game.tick_count() < at + limit {
        let acting = live || game.turn().phase == TurnPhase::Action;
        let input = TickInput {
            buttons: buttons::HOVER,
            aim: if matches!(effect, TideLoad::Charge) {
                49152
            } else {
                0
            },
            act: if !acting {
                None
            } else if !cast && (live || cleansed) {
                Some(Act::Cast { slot: 0, power: 90 })
            } else {
                Some(Act::Swift { power: 100 })
            },
        };
        events.clear();
        if live {
            game.tick_multi(
                &[
                    input,
                    TickInput {
                        buttons: buttons::HOVER,
                        ..Default::default()
                    },
                ],
                &mut events,
            );
        } else {
            game.tick(input, &mut events);
        }
        if let Some(s) = &mut copy {
            let s: &mut Sim = s;
            let mut other = Vec::new();
            if live {
                s.tick_multi(
                    &[
                        input,
                        TickInput {
                            buttons: buttons::HOVER,
                            ..Default::default()
                        },
                    ],
                    &mut other,
                )
            } else {
                s.tick(input, &mut other)
            }
            assert_eq!(events, other);
            if game.tick_count().is_multiple_of(60) {
                assert_eq!(s.state_hash(), game.state_hash());
            }
        }
        for e in &events {
            match e {
                SimEvent::Cast { slot: 0, .. } => cast = true,
                SimEvent::SwiftCast { utility, .. } if *utility == cleanse => cleansed = true,
                SimEvent::Damage {
                    amount: 7_500,
                    cause: sim::DamageCause::Tide,
                    by: None,
                    ..
                } => pulses += 1,
                _ => {}
            }
        }
        if !saw
            && match effect {
                TideLoad::Well => game
                    .active_phenomena()
                    .any(|w| w.vortex_radius == sim::enhancement::WORLD_SPAN),
                TideLoad::Cloud => game.plume_sustain_left().is_some(),
                TideLoad::Charge => game.pending_fuses().any(|(_, _, total)| total > 10_000),
            }
        {
            saw = true;
            copy = Some(restore(&mut game));
        }
        assert_eq!(game.full_lava_tide(), enabled);
    }
    eprintln!(
        "full tide {mode:?} {effect:?} enabled={enabled}, cast={cast}, active={saw}, cleanse={cleansed}, pulses={pulses}, elapsed={}, turns={}, result={:?}",
        game.tick_count() - at,
        game.turn().turn - turn,
        game.turn().outcome
    );
    assert!(cast && saw && cleansed);
    assert_eq!(copy.unwrap().state_hash(), game.state_hash());
    if enabled {
        assert!(pulses > 0);
        assert!(game.turn().outcome.is_some());
        if !live {
            assert!(game.turn().turn - turn < 120);
        }
    } else {
        assert_eq!(pulses, 0);
        assert!(!game.turn().sudden_death);
    }
}

#[test]
fn maximum_fields_and_sticky_charges_cannot_outlast_the_final_tide() {
    for mode in [MatchMode::Duel, MatchMode::Live] {
        for effect in [TideLoad::Well, TideLoad::Cloud, TideLoad::Charge] {
            for enabled in [true, false] {
                burn_with_effect(mode, effect, enabled);
            }
        }
    }
}

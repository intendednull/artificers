//! End-to-end charge, host, proximity and delayed payload checks.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, ModuleRef, SandboxOp, SeatId, Sim,
    SimEvent, Tables, TickInput, TurnPhase, WindPreset, buttons,
};
use std::sync::{Arc, OnceLock};

const FLOOR: u16 = 112;

fn arena(recipe: &str, wall: bool, mode: MatchMode, hp: u16) -> Sim {
    with_second_spell(recipe, None, wall, mode, hp)
}

fn with_second_spell(
    recipe: &str,
    second: Option<&str>,
    wall: bool,
    mode: MatchMode,
    hp: u16,
) -> Sim {
    static SHIPPED: OnceLock<Arc<Tables>> = OnceLock::new();
    let t = SHIPPED.get_or_init(|| {
        let source = content::load(&content::builtin::files()).unwrap();
        Arc::new(content::compile(&source).unwrap())
    });
    let material = |name| MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8);
    let mut init = MatchInit::duel(2, t);
    init.config.mode = mode;
    init.config.hp = hp;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(256, 128);
    init.level.spawns = vec![(32, FLOOR - 1), (if wall { 200 } else { 96 }, FLOOR - 1)];
    init.level.cells[usize::from(FLOOR) * 256..].fill(material("Bedrock"));
    if wall {
        for y in 16..usize::from(FLOOR) {
            init.level.cells[256 * y + 88..256 * y + 96].fill(material("Stone"));
        }
    }
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0].0 = recipe
        .split_whitespace()
        .map(|word| {
            let (id, mat) = word
                .split_once(':')
                .map_or((word, None), |(id, mat)| (id, Some(material(mat))));
            ModuleRef {
                module: t.modules.iter().position(|m| m.id == id).expect(id) as u8,
                material: mat,
            }
        })
        .collect();
    if let Some(recipe) = second {
        book.spells[1] = content::starter::recipe(t, 1, recipe).unwrap();
    }
    sim::validate_spellbook(t, book).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    while sim.turn().phase == TurnPhase::TurnIntro {
        sim.tick(TickInput::default(), &mut Vec::new());
    }
    sim
}

fn launch() -> TickInput {
    TickInput {
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..Default::default()
    }
}

fn launches(events: &[SimEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count()
}

#[test]
fn charges_cast_on_consecutive_turns_can_release_on_the_same_tick() {
    // A 16.5-second charge, then two turns later a 6.5-second one: ten seconds of the world's time, which stands
    // while the players aim. The opponent passes. This uses ordinary duel timing throughout.
    let mut world = with_second_spell(
        "ball straight sticky duration_up duration_up duration_up timed_fuse line",
        Some("ball straight sticky duration_up timed_fuse line"),
        true,
        MatchMode::Duel,
        300,
    );
    let mut back: Option<Sim> = None;
    let mut out = vec![];
    let mut second = None;
    let mut released = vec![];
    for tick in 1..=2_000 {
        let aims = |seat| {
            world.turn().phase == TurnPhase::Action
                && world.needs() == sim::Needs::Input(SeatId(seat))
        };
        let input = if tick == 1 {
            launch()
        } else if second.is_none() && world.turn().turn == 2 && aims(0) {
            second = Some(tick);
            TickInput {
                aim: 4096,
                act: Some(Act::Cast {
                    slot: 1,
                    power: 100,
                }),
                ..Default::default()
            }
        } else if aims(1) {
            TickInput {
                act: Some(Act::EndTurn),
                ..Default::default()
            }
        } else {
            TickInput::default()
        };
        out.clear();
        world.tick(input, &mut out);
        match launches(&out) {
            0 => {}
            n => released.push((tick, n)),
        }
        if let Some(copy) = &mut back {
            let mut other = vec![];
            copy.tick(input, &mut other);
            assert_eq!(out, other);
            assert_eq!(world.state_hash(), copy.state_hash(), "tick {tick}");
        }
        // Three seconds into the second one, both have landed.
        if second.is_some_and(|t| tick == t + 180) {
            let charges: Vec<_> = world.pending_fuses().collect();
            assert_eq!(charges.len(), 2);
            assert_ne!(charges[0].0, charges[1].0);
            assert_eq!(charges[0].1, charges[1].1);
            back = Some(Sim::restore(world.tables().clone(), &world.snapshot()).unwrap());
        }
    }
    let second = second.expect("the second cast");
    assert!(back.is_some());
    assert!(
        matches!(released[..], [(1, 1), (t, 1), (_, 2)] if t == second),
        "{released:?}"
    );
    assert!(world.pending_fuses().next().is_none());
}

#[test]
fn staggered_landings_release_together_across_turns_and_restore() {
    let mut sim = arena(
        "ball sticky straight split duration_up duration_up timed_fuse line",
        true,
        MatchMode::Duel,
        300,
    );
    assert_eq!(sim.turn().active_artificer, Some(ArtificerId(0)));
    let mut back: Option<Sim> = None;
    let mut landed = [None; 2];
    let mut events = Vec::new();
    // Two charges share the ten seconds that Duration bought. The delay of the Fuse itself is flight
    // time, which shrinks with the square root, so that both still go off at half the distance.
    let mut handover = None;
    let (mut age, mut released) = (0u16, None);
    for elapsed in 1..=2_000u16 {
        events.clear();
        // At rest the charges wait while the world stands.
        let runs = elapsed == 1 || !sim.world_stands();
        let input = if elapsed == 1 {
            launch()
        } else {
            TickInput::default()
        };
        sim.tick(input, &mut events);
        age += u16::from(runs);
        if sim.turn().turn > 0 {
            handover.get_or_insert(elapsed);
        }
        if let Some(back) = back.as_mut() {
            let mut replay = Vec::new();
            back.tick(TickInput::default(), &mut replay);
            assert_eq!(events, replay);
            assert_eq!(sim.state_hash(), back.state_hash(), "tick {elapsed}");
        }
        let charges = sim.pending_fuses().collect::<Vec<_>>();
        if age < 363 {
            assert_eq!(charges.len(), 2);
            for (i, tip) in sim.body_adornments().enumerate() {
                if tip.contact.is_some() {
                    landed[i].get_or_insert(elapsed);
                }
            }
            for (_, left, total) in charges {
                assert_eq!((left, total), (363 - age, 363));
            }
        } else {
            assert!(charges.is_empty());
        }
        if age == 330 && back.is_none() {
            back = Some(Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap());
        }
        let release = age == 363 && released.is_none();
        if release {
            released = Some(elapsed);
        }
        assert_eq!(
            launches(&events),
            if elapsed == 1 || release { 2 } else { 0 },
            "tick {elapsed}"
        );
    }
    assert!(released.is_some_and(|t| t > 363), "in the next turn");
    assert!(landed.iter().all(Option::is_some));
    assert_ne!(
        landed[0], landed[1],
        "the floor and wall were reached separately"
    );
    assert_eq!(
        handover,
        // The cast tick itself is the first tick of Retreat.
        Some(180 + 90 + 60),
        "charges must not extend Chaos"
    );
}

#[test]
fn a_sticky_fuse_keeps_its_offset_on_a_moving_player_and_drops_on_leave() {
    let mut sim = arena(
        "ball sticky straight timed_fuse line",
        false,
        MatchMode::Sandbox,
        300,
    );
    let mut events = Vec::new();
    sim.tick(launch(), &mut events);
    let mut offset = None;
    let mut first = None;
    for tick in 2..=24 {
        sim.tick_multi(
            &[
                TickInput::default(),
                TickInput {
                    buttons: buttons::RIGHT,
                    ..Default::default()
                },
            ],
            &mut events,
        );
        let tip = sim.body_adornments().next().unwrap();
        if let Some(c) = tip.contact {
            let host = sim.artificers()[1].pos;
            assert_eq!(i32::from(c.0), host.x - tip.at.x);
            assert_eq!(i32::from(c.1), host.y - tip.at.y);
            assert_eq!(*offset.get_or_insert(c), c);
            first.get_or_insert(tip.at);
        }
        assert_eq!(sim.pending_fuses().next().unwrap().1, 90 - tick);
        if tick == 16 {
            sim = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
        }
    }
    let last = sim.body_adornments().next().unwrap();
    assert_ne!(first.unwrap(), last.at);
    assert!(last.contact.is_some());
    sim.remove_seat(SeatId(1));
    assert!(sim.body_adornments().next().unwrap().contact.is_none());
    assert_eq!(sim.pending_fuses().next().unwrap(), (last.at, 66, 90));
    Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
}

#[test]
fn immediate_respawn_cannot_carry_an_old_charge() {
    let mut sim = arena(
        "ball sticky straight timed_fuse line",
        false,
        MatchMode::Sandbox,
        1,
    );
    let mut events = Vec::new();
    sim.tick(launch(), &mut events);
    for _ in 0..15 {
        sim.tick(TickInput::default(), &mut events);
    }
    assert!(events.iter().any(|e| matches!(
        e,
        SimEvent::Respawned {
            artificer: ArtificerId(1),
            ..
        }
    )));
    let tip = sim.body_adornments().next().unwrap();
    assert!(
        tip.contact.is_none()
            || tip
                .contact
                .is_some_and(|(dx, dy)| dx.abs() <= 1 && dy.abs() <= 1)
    );
    assert_eq!(sim.pending_fuses().next().unwrap().1, 74);
}

#[test]
fn sticky_when_near_ignores_its_host_and_activates_once_on_a_bystander() {
    let mut sim = arena(
        "ball sticky straight when_near line",
        false,
        MatchMode::Sandbox,
        300,
    );
    let mut events = Vec::new();
    sim.tick(launch(), &mut events);
    for _ in 0..80 {
        sim.tick(TickInput::default(), &mut events);
    }
    let tip = sim
        .body_adornments()
        .next()
        .expect("the host must not set off its own trap");
    assert!(tip.planted && tip.sensor_armed && tip.contact.is_some());
    assert_eq!(sim.artificers()[1].hp, 300);
    let mut sim = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
    events.clear();
    sim.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                x: tip.at.x as u16 - 12,
                y: FLOOR - 1,
            })),
            ..Default::default()
        },
        &mut events,
    );
    for _ in 0..5 {
        sim.tick(TickInput::default(), &mut events);
    }
    assert_eq!(launches(&events), 1, "{events:?}");
    assert!(sim.bodies().is_empty());
}

#[test]
fn short_fuses_release_on_tick_thirty_even_on_a_moving_stream() {
    for carrier in [
        "ball straight sticky",
        "gas",
        "liquid:Water",
        "brush:Ice",
        "line",
    ] {
        let mut sim = arena(
            &format!("{carrier} short_fuse line"),
            true,
            MatchMode::Sandbox,
            300,
        );
        for elapsed in 1..=50 {
            let mut out = Vec::new();
            sim.tick(
                if elapsed == 1 {
                    launch()
                } else {
                    TickInput::default()
                },
                &mut out,
            );
            assert_eq!(
                launches(&out),
                // An instant Line spawns a flash and a separate fuse marker.
                usize::from(elapsed == 1 || elapsed == 30)
                    + usize::from(elapsed == 1 && carrier == "line"),
                "{carrier} tick {elapsed}: {out:?}"
            );
        }
    }
}

#[test]
fn ten_duration_levels_survive_the_projectile_lifetime_cap() {
    for (timer, delay) in [("short_fuse", 3030), ("timed_fuse", 3090)] {
        let recipe = format!("ball straight {}{timer} line", "duration_up ".repeat(10));
        let mut sim = arena(&recipe, true, MatchMode::Sandbox, 300);
        let mut events = Vec::new();
        for elapsed in 1..=delay {
            events.clear();
            sim.tick(
                if elapsed == 1 {
                    launch()
                } else {
                    TickInput::default()
                },
                &mut events,
            );
            if elapsed == delay {
                assert_eq!(launches(&events), 1);
                assert!(sim.pending_fuses().next().is_none());
            } else {
                let (_, left, total) = sim.pending_fuses().next().expect("ongoing timer");
                assert_eq!((left, total), (delay - elapsed, delay));
                assert_eq!(launches(&events), usize::from(elapsed == 1));
            }
            if elapsed == 601 {
                sim = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
            }
        }
    }
}

#[test]
fn destroying_the_contact_pixel_releases_a_charge_without_restarting_its_fuse() {
    let mut sim = arena("ball sticky timed_fuse line", true, MatchMode::Sandbox, 300);
    let mut events = Vec::new();
    sim.tick(launch(), &mut events);
    for _ in 1..12 {
        sim.tick(TickInput::default(), &mut events);
    }
    let tip = sim.body_adornments().next().unwrap();
    let (dx, dy) = tip.contact.unwrap();
    let x = (tip.at.x + i32::from(dx)) as u16;
    let y = (tip.at.y + i32::from(dy)) as u16;
    assert_eq!(x, 88);
    sim.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::Paint {
                x,
                y,
                mat: MatId::AIR,
                radius: 1,
            })),
            ..Default::default()
        },
        &mut events,
    );
    assert!(sim.body_adornments().next().unwrap().contact.is_none());
    assert_eq!(sim.pending_fuses().next().unwrap().1, 77);
    for _ in 13..90 {
        sim.tick(TickInput::default(), &mut events);
    }
    assert_eq!(launches(&events), 2);
}

#[test]
fn resting_ball_arms_one_second_after_landing_and_trips_once() {
    let mut sim = arena(
        "ball straight when_near line",
        true,
        MatchMode::Sandbox,
        300,
    );
    let mut events = Vec::new();
    sim.tick(launch(), &mut events);
    for _ in 1..12 {
        if sim.body_adornments().any(|tip| tip.planted) {
            break;
        }
        sim.tick(TickInput::default(), &mut events);
    }
    let charge = sim.body_adornments().next().unwrap();
    assert!(charge.planted && !charge.sensor_armed);
    sim.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                x: 74,
                y: FLOOR - 1,
            })),
            ..Default::default()
        },
        &mut events,
    );
    for _ in 1..59 {
        sim.tick(TickInput::default(), &mut events);
    }
    assert_eq!(launches(&events), 1);
    sim.tick(TickInput::default(), &mut events);
    assert_eq!(launches(&events), 2);
    assert!(sim.bodies().is_empty());
}

#[test]
fn sticky_standalone_holds_briefly_and_on_impact_releases_immediately() {
    for immediate in [false, true] {
        let spell = if immediate {
            "ball sticky straight on_impact line"
        } else {
            "ball sticky straight"
        };
        let mut sim = arena(spell, true, MatchMode::Sandbox, 300);
        let recipe = content::starter::recipe(sim.tables(), 0, spell).unwrap();
        assert_eq!(sim::rune_activity(sim.tables(), &recipe.0)[1], !immediate);
        let mut contact = None;
        let mut attached_ticks = 0;
        for tick in 1..=40 {
            let mut events = Vec::new();
            sim.tick(
                if tick == 1 {
                    launch()
                } else {
                    TickInput::default()
                },
                &mut events,
            );
            if events.iter().any(|e| matches!(e, SimEvent::Impact { .. })) {
                contact = Some(tick);
                assert_eq!(launches(&events), usize::from(immediate));
            }
            if sim.body_adornments().any(|tip| tip.contact.is_some()) {
                attached_ticks += 1;
            }
        }
        assert!(contact.is_some());
        assert_eq!(attached_ticks, if immediate { 0 } else { 18 });
        assert!(sim.bodies().is_empty());
    }
}

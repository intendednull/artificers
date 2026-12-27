//! The card's "Throws N px/s" against the world: shots at a standing player from several places, and the
//! first sideways speed that they give.
use sim::*;
use std::sync::Arc;

/// The highest sideways speed after the hit, in Fx per tick.
fn thrown(t: &Arc<Tables>, spell: &SpellRef, (gap, deg, power): (u16, i32, u8)) -> Option<Fx> {
    let bedrock = MatId(
        t.materials
            .iter()
            .position(|m| m.name == "Bedrock")
            .unwrap() as u8,
    );
    let mut init = MatchInit::duel(33, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 1_000;
    init.level = Level::flat(384, 160);
    for (y, row) in init.level.cells.chunks_mut(384).enumerate() {
        row.fill(if y > 120 { bedrock } else { MatId::AIR });
    }
    init.level.spawns = vec![(100, 120)];
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = spell.clone();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = vec![];
    let act = |act| TickInput {
        act: Some(act),
        aim: (deg.rem_euclid(360) * 65_536 / 360) as u16,
        ..TickInput::default()
    };
    let dummy = SandboxOp::SpawnDummy {
        x: 100 + gap,
        y: 120,
    };
    sim.tick(act(Act::Sandbox(dummy)), &mut events);
    for _ in 0..8 {
        sim.tick(TickInput::default(), &mut events);
    }
    sim.tick(act(Act::Cast { slot: 0, power }), &mut events);
    let mut fastest = 0;
    for _ in 0..60 {
        fastest = fastest.max(sim.artificers()[1].vx);
        sim.tick(TickInput::default(), &mut events);
    }
    (fastest > 0).then_some(fastest)
}

#[test]
fn a_direct_hit_throws_as_fast_as_the_card_says() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let shots = [
        (50, 0, 100),
        (50, 5, 100),
        (50, 358, 100),
        (80, 3, 100),
        (40, 8, 60),
    ];
    let mut wrong = String::new();
    for base in [
        "ball",
        "ball element:Water",
        "ball element:Electricity",
        "ball explosive",
        "ball explosive size_up size_up size_up",
        "ball straight explosive",
        "line",
        "line element:Electricity",
        "liquid:Water",
        "liquid:Water explosive",
        "brush:Stone",
        "ball sticky explosive",
        "ball sticky short_fuse gas",
    ] {
        for force in [0, 1, 2, 3, 5] {
            let spec = format!("{base}{}", " force_up".repeat(force));
            let spell = content::starter::recipe(&t, 0, &spec).unwrap();
            let card = sim::throw(&t, &spell.0).map_or(0, |p| i32::from(p.speed));
            let real: Vec<_> = shots
                .iter()
                .filter_map(|&s| thrown(&t, &spell, s))
                .map(|v| v * TICKS_PER_SECOND as i32 / 256)
                .collect();
            // Friction takes 11 px/s before the first look, and a slanted shot is a little slower sideways.
            let fits = |v: &i32| (card - 16..=card + 4).contains(v);
            // A Ball goes off where it touches. The tip of a jet can end higher up or further on.
            let all = base.starts_with("ball");
            if real.is_empty() != (card == 0)
                || all && !real.iter().all(fits)
                || real.iter().max().is_some_and(|v| !fits(v))
            {
                wrong.push_str(&format!("{spec}: card {card}, shots {real:?}\n"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn an_exploding_ball_reaches_the_limit_at_three_levels_of_force() {
    let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
    let card = |force: usize| {
        let spec = format!("ball explosive{}", " force_up".repeat(force));
        let spell = content::starter::recipe(&t, 0, &spec).unwrap();
        let p = sim::throw(&t, &spell.0).unwrap();
        (p.speed / 10 * 10, p.limit)
    };
    let read = [0, 1, 2, 3, 5].map(card);
    assert_eq!(
        read,
        [
            (450, false),
            (540, false),
            (630, false),
            (720, true),
            (720, true)
        ]
    );
    // A plume pushes with its wind. A mine lies still, so only what it releases can throw.
    let read = |spec| sim::throw(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
    for still in [
        "gas element:Electricity force_up",
        "ball force_up force_up when_near gas",
        "ball when_near line",
    ] {
        assert_eq!(read(still), None, "{still}");
    }
    assert_eq!(
        read("ball when_near ball explosive").unwrap().speed / 10,
        45
    );
    assert_eq!((sim::PLAIN_THROW, sim::WALK_SPEED), (180, 60));
}

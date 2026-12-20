//! The Foundry is a medium arena, with a safe opening and two different
//! casting lanes under the bell. Exercise the authored PNG, startup and
//! the actual sim, including a complete six-player roster.
use content::{LocalSeat, builtin, compile, load, local_start, resolve, spellbooks};
use sim::{Act, MatchConfig, MatchMode, Needs, Sim, SimEvent, TeamId, TickInput};
use std::sync::Arc;

fn opening(seed: u64, count: u8) -> Sim {
    let set = load(&builtin::files()).unwrap();
    let tables = Arc::new(compile(&set).unwrap());
    let level = builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "belltower_foundry")
        .unwrap()
        .1;
    let book = spellbooks(&set, &tables)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "Ignis")
        .unwrap();
    let seats = (0..count)
        .map(|i| LocalSeat {
            team: TeamId(i),
            spellbook: book.clone(),
            skin: None,
        })
        .collect::<Vec<_>>();
    let mut config = MatchConfig::duel();
    if count > 2 {
        config.mode = MatchMode::FreeForAll;
    }
    let (start, blobs) = local_start(seed, config, &level, &seats).unwrap();
    let init = resolve(&start, &blobs, &tables).unwrap();
    let mut sim = Sim::new(tables, &init).unwrap();
    assert_eq!(sim.size(), content::MAP_SIZE_MEDIUM);
    assert_eq!(sim.artificers().len(), usize::from(count));
    let mut events = Vec::new();
    for _ in 0..180 {
        if matches!(sim.needs(), Needs::Input(_)) {
            return sim;
        }
        events.clear();
        sim.tick(TickInput::default(), &mut events);
        no_hit(&events);
    }
    panic!("opening action never arrived");
}

fn no_hit(events: &[SimEvent]) {
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SimEvent::Explosion { .. } | SimEvent::Damage { .. }))
    );
}

#[test]
fn six_spawns_are_safe_and_the_bell_holds_until_hit() {
    let mut sim = opening(42, 6);
    let mut events = Vec::new();
    for _ in 0..600 {
        events.clear();
        sim.tick(TickInput::default(), &mut events);
        no_hit(&events);
    }
    sim.check_actors().unwrap();
    sim.check_cells().unwrap();
}

#[test]
fn both_sides_can_break_the_clapper_and_spill_the_mould() {
    for seed in [42, 43] {
        let mut world = opening(seed, 2);
        let me = world.turn().active_artificer.unwrap();
        let actor = world.artificers().into_iter().find(|a| a.id == me).unwrap();
        // Aim Magma Lance through the powder-filled clapper from either ledge.
        let rise = (35 * 65_536 / 360) as u16;
        let aim = if actor.pos.x < 384 {
            rise
        } else {
            32_768 - rise
        };
        let mut events = Vec::new();
        let mut bursts = 0;
        let mut peak = 0;
        for tick in 0..240 {
            events.clear();
            world.tick(
                TickInput {
                    aim,
                    act: (tick == 0).then_some(Act::Cast {
                        slot: 3,
                        power: 100,
                    }),
                    ..TickInput::default()
                },
                &mut events,
            );
            bursts += events
                .iter()
                .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                .count();
            if tick % 8 == 0 {
                // Between the lip and the pit, excluding the stove windows.
                let falling = world
                    .cells()
                    .chunks_exact(768)
                    .skip(195)
                    .take(160)
                    .flat_map(|row| &row[250..518])
                    .filter(|c| c.mat == sim::MatId(18))
                    .count();
                peak = peak.max(falling);
            }
        }
        assert!(
            bursts >= 30 && peak >= 32,
            "seed {seed}: {bursts} bursts and {peak} falling lava cells"
        );
        world.check_cells().unwrap();
        world.check_actors().unwrap();
    }
}

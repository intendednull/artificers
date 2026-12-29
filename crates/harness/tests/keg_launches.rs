//! Five contacts on the four-keg bridge and its long fuse that used to stop
//! within three pixels. Same positions and cast times as the SIM 44 survey.
use sim::{Act, ArtificerId, DamageKind, MatId, Sim, SimEvent, TickInput, TurnPhase};

#[test]
fn sparks_at_the_edge_of_a_chain_do_not_catch_the_player() {
    let (tables, _) = harness::play::content().unwrap();
    let mut level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "gallows_bridges")
        .unwrap()
        .1;
    let mut book = tables.default_spellbook.clone();
    for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
        spell.0.clear();
    }
    book.spells[0] =
        content::starter::recipe(&tables, 0, "ball straight element:Fire explosive").unwrap();
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let mat = |name: &str| {
        MatId(
            tables
                .materials
                .iter()
                .position(|m| m.name == name)
                .unwrap() as u8,
        )
    };
    for (trail, delay, mark) in [
        (false, 18, 295),
        (true, 0, 295),
        (true, 0, 298),
        (true, 12, 295),
        (true, 18, 295),
    ] {
        let mut rect = |a: usize, b: usize, c: usize, d: usize, m: MatId| {
            for y in b..=d {
                level.cells[y * 512 + a..=y * 512 + c].fill(m);
            }
        };
        rect(114, 0, 398, 155, MatId::AIR);
        rect(118, 156, 394, 161, mat("Stone"));
        rect(118, 162, 394, 164, mat("Wood"));
        if trail {
            rect(160, 152, 285, 155, mat("Gunpowder"));
            rect(160, 143, 165, 155, mat("Gunpowder"));
        } else {
            for x in [230, 244, 258, 272] {
                rect(x, 142, x + 13, 155, mat("Wood"));
                rect(x + 1, 143, x + 12, 154, mat("Gunpowder"));
            }
        }
        level.meta.spawns = vec![[if trail { 140 } else { 189 }, 155], [mark, 155]];
        let mut config = sim::MatchConfig::duel();
        config.hp = 300;
        let (start, blobs) = content::local_start(4, config, &level, &seats).unwrap();
        let init = content::resolve(&start, &blobs, &tables).unwrap();
        let mut world = Sim::new(tables.clone(), &init).unwrap();
        let origin = world.artificers()[1].pos;
        let mut events = Vec::new();
        let mut blast = 0;
        let mut apex = 0;
        let mut across = 0;
        let mut embers = false;
        let mut cast = false;
        let ember = mat("Ember");
        for tick in 0..205 {
            let mut input = TickInput::default();
            if tick == 90 + delay {
                assert_eq!(world.turn().phase, TurnPhase::Action);
                assert!(world.artificers()[1].grounded);
                input.act = Some(Act::Cast {
                    slot: 0,
                    power: 100,
                });
            }
            events.clear();
            world.tick(input, &mut events);
            for event in &events {
                match event {
                    SimEvent::Cast {
                        artificer: ArtificerId(0),
                        slot: 0,
                        ..
                    } => cast = true,
                    SimEvent::Damage {
                        artificer: ArtificerId(1),
                        kind: DamageKind::Blast,
                        ticked: true,
                        amount,
                        ..
                    } => {
                        blast += *amount;
                        embers |= world.cells().iter().any(|c| c.mat == ember);
                        let mut copy = Sim::restore(tables.clone(), &world.snapshot()).unwrap();
                        assert_eq!(world.state_hash(), copy.state_hash());
                    }
                    _ => {}
                }
            }
            let now = world.artificers()[1].pos;
            across = across.max(now.x - origin.x);
            apex = apex.max(origin.y - now.y);
        }
        assert!(cast && embers);
        assert_eq!(blast, 20);
        assert!(
            across >= 80 && apex >= 40,
            "trail {trail}, delay {delay}, mark {mark}: {across} across and {apex} up"
        );
    }
}

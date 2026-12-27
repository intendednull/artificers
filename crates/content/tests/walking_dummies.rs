//! The Practice walker supplies buttons in both sandboxes. The ordinary
//! actor step, spell sensors and material contact still decide what happens.
use sim::{Act, Level, MatId, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables, TickInput};
use std::sync::Arc;

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

fn arena(t: &Tables) -> MatchInit {
    let mut init = MatchInit::duel(410, t);
    init.config.mode = MatchMode::Sandbox;
    init.seats.truncate(1);
    init.level = Level::flat(256, 144);
    init.level.spawns = vec![(24, 142)];
    init
}

fn tick(s: &mut Sim, act: Option<Act>) -> Vec<SimEvent> {
    let mut events = Vec::new();
    s.tick(
        TickInput {
            act,
            ..Default::default()
        },
        &mut events,
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SimEvent::InputRejected { .. }))
    );
    events
}

fn tool(s: &mut Sim, op: SandboxOp) {
    tick(s, Some(Act::Sandbox(op)));
}

fn x(s: &Sim) -> i32 {
    let d = s.artificers()[1];
    assert!(d.alive && d.seat.is_none());
    d.pos.x
}

#[test]
fn walks_at_player_speed_turns_at_walls_and_an_abyss_and_stops() {
    let t = tables();
    let mut init = arena(&t);
    // A solid wall to the right and a bottomless ravine to the left.
    for y in 115..143 {
        init.level.cells[y * 256 + 164..y * 256 + 170].fill(MatId(1));
    }
    init.level.cells[143 * 256 + 48..143 * 256 + 80].fill(MatId::AIR);
    for shared in [false, true] {
        let mut s = if shared {
            Sim::new_open_sandbox(t.clone(), &init)
        } else {
            Sim::new(t.clone(), &init)
        }
        .unwrap();
        assert!(!s.walking_dummies());
        tool(&mut s, SandboxOp::SpawnDummy { x: 132, y: 142 });
        for _ in 0..60 {
            tick(&mut s, None);
        }
        assert_eq!(x(&s), 132);
        tool(&mut s, SandboxOp::WalkDummies(true));
        for _ in 0..19 {
            tick(&mut s, None);
        }
        assert_eq!(x(&s), 152);
        for _ in 0..28 {
            tick(&mut s, None);
        }
        assert!(x(&s) < 152);
        // Restore on the return leg, when facing disagrees with the initial direction.
        let mut other = Sim::restore(t.clone(), &s.snapshot()).unwrap();
        assert!(other.walking_dummies());
        let mut min = x(&s);
        let mut max = min;
        for _ in 0..190 {
            tick(&mut s, None);
            tick(&mut other, None);
            assert_eq!(s.state_hash(), other.state_hash());
            min = min.min(x(&s));
            max = max.max(x(&s));
        }
        assert!(min < 87 && max == 160, "range {min}..{max}");
        tool(&mut s, SandboxOp::WalkDummies(false));
        for _ in 0..12 {
            tick(&mut s, None);
        }
        let stopped = x(&s);
        for _ in 0..60 {
            tick(&mut s, None);
        }
        assert_eq!(x(&s), stopped);
    }
}

#[test]
fn walks_down_a_survivable_drop_and_wades_through_acid() {
    let t = tables();
    let mut init = arena(&t);
    // A 12 px step down, then an acid bath across the arena.
    let acid = MatId(t.materials.iter().position(|m| m.name == "Acid").unwrap() as u8);
    for y in 131..143 {
        init.level.cells[y * 256..y * 256 + 98].fill(MatId(1));
        init.level.cells[y * 256 + 98..y * 256 + 256].fill(acid);
    }
    init.level.spawns[0] = (24, 130);
    let mut s = Sim::new(t, &init).unwrap();
    tool(&mut s, SandboxOp::WalkDummies(true));
    tool(&mut s, SandboxOp::SpawnDummy { x: 72, y: 130 });
    let hp = s.artificers()[1].hp;
    for _ in 0..90 {
        tick(&mut s, None);
    }
    assert!(x(&s) > 108);
    assert!(s.artificers()[1].hp < hp);
}

#[test]
fn walking_into_an_armed_ball_sets_it_off() {
    let t = tables();
    let mut init = arena(&t);
    let book = &mut init.seats[0].spellbook;
    for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
        spell.0.clear();
    }
    book.spells[0] = content::starter::recipe(&t, 0, "ball when_near gas").unwrap();
    let mut s = Sim::new_open_sandbox(t, &init).unwrap();
    tool(&mut s, SandboxOp::SpawnDummy { x: 172, y: 142 });
    tick(&mut s, Some(Act::Cast { slot: 0, power: 55 }));
    for _ in 0..90 {
        tick(&mut s, None);
    }
    let id = s
        .body_adornments()
        .find(|b| b.mine && b.sensor_armed)
        .unwrap()
        .id;
    let hp = s.artificers()[1].hp;
    tool(&mut s, SandboxOp::WalkDummies(true));
    for _ in 0..360 {
        if tick(&mut s, None)
            .iter()
            .any(|e| matches!(e, SimEvent::Impact { body, .. } if body.0 == id))
        {
            assert!(s.artificers()[1].hp < hp);
            return;
        }
    }
    panic!("the walker never set off the mine");
}

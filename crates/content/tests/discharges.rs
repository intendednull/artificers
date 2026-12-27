//! What a client reads to draw lightning running through a cloud, and that reading it changes nothing.
use sim::{
    Act, GAS_H, GAS_W, Level, MatId, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables,
    TickInput, WindPreset, view::Discharge,
};
use std::sync::Arc;

const CLOUD: u8 = 0;
const LINE: u8 = 1;
const BALL: u8 = 2;

/// One caster on a long floor, with a charged cloud, a bolt and an electric ball.
fn arena() -> Sim {
    let t: Arc<Tables> =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut init = MatchInit::duel(33, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(512, 288);
    init.level.cells[181 * 512..].fill(MatId(1));
    // A wall for the ball, inside the cloud.
    for row in init.level.cells.chunks_mut(512).take(181).skip(100) {
        row[120..130].fill(MatId(1));
    }
    init.level.spawns = vec![(32, 180)];
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
        slot.0.clear();
    }
    for (slot, spell) in [
        (CLOUD, "gas element:Electricity duration_up"),
        (LINE, "line element:Electricity range_up"),
        (BALL, "ball element:Electricity"),
    ] {
        let slot = usize::from(slot);
        book.spells[slot] = content::starter::recipe(&t, slot, spell).unwrap();
    }
    let mut sim = Sim::new(t, &init).unwrap();
    tick(&mut sim, Some(Act::Sandbox(SandboxOp::NoCooldowns(true))));
    sim
}

fn tick(sim: &mut Sim, act: Option<Act>) -> Vec<SimEvent> {
    let mut events = vec![];
    let input = TickInput {
        act,
        ..TickInput::default()
    };
    sim.tick(input, &mut events);
    events
}

fn cast(slot: u8) -> Option<Act> {
    Some(Act::Cast { slot, power: 100 })
}

#[test]
fn a_bolt_and_a_ball_leave_a_record_and_the_clouds_own_pulse_does_not() {
    let mut sim = arena();
    tick(&mut sim, cast(LINE));
    assert_eq!(sim.recent_discharges().count(), 0, "clear air");
    for _ in 0..30 {
        tick(&mut sim, None);
    }
    tick(&mut sim, cast(CLOUD));
    for _ in 0..60 {
        tick(&mut sim, None);
        assert_eq!(sim.recent_discharges().count(), 0, "the cloud alone");
    }
    for slot in [LINE, BALL] {
        tick(&mut sim, cast(slot));
        let found = (0..90).find(|_| {
            sim.recent_discharges().next().is_some() || {
                tick(&mut sim, None);
                false
            }
        });
        assert!(found.is_some(), "spell {slot}");
        let d = sim.recent_discharges().next().unwrap().clone();
        assert_eq!(d.tick, sim.tick_count(), "seen in its own tick");
        assert!((2..=Discharge::CELLS).contains(&d.cells.len()));
        // It enters where the lightning is, and every other cell hangs on one before it.
        let xy = |c: u16| (i32::from(c % GAS_W), i32::from(c / GAS_W));
        let (x, y) = xy(d.cells[0]);
        assert!((x - d.at.x * i32::from(GAS_W) / 512).abs() <= 1);
        assert!((y - d.at.y * i32::from(GAS_H) / 288).abs() <= 1);
        for (i, &c) in d.cells.iter().enumerate().skip(1) {
            let (x, y) = xy(c);
            let before = d.cells[..i].iter().map(|&c| xy(c));
            assert!(
                before
                    .into_iter()
                    .any(|(a, b)| (a - x).abs() + (b - y).abs() == 1)
            );
        }
        // It stays for half a second, also for a page that shows many ticks at once, and is then gone.
        for _ in 1..Discharge::TICKS {
            tick(&mut sim, None);
            assert_eq!(sim.recent_discharges().next(), Some(&d));
        }
        tick(&mut sim, None);
        assert_eq!(sim.recent_discharges().count(), 0);
    }
}

#[test]
fn reading_the_discharges_changes_neither_hash_nor_snapshot() {
    let (mut read, mut unread) = (arena(), arena());
    let mut restored = None;
    let (mut seen, mut most) = (0, 0);
    for t in 0..240 {
        let act = match t {
            10 => cast(CLOUD),
            // More at once than are kept.
            60..75 => cast(LINE),
            _ => None,
        };
        tick(&mut read, act);
        tick(&mut unread, act);
        let now = read.recent_discharges().filter(|d| !d.cells.is_empty());
        let now = now.count();
        seen += now;
        most = most.max(now);
        assert_eq!(read.state_hash(), unread.state_hash(), "tick {t}");
        assert_eq!(read.snapshot(), unread.snapshot(), "tick {t}");
        // A page that joins now has none of them, and the same world.
        if t == 75 {
            let copy = Sim::restore(read.tables().clone(), &read.snapshot()).unwrap();
            assert_eq!(copy.recent_discharges().count(), 0);
            restored = Some(copy);
        } else if let Some(copy) = &mut restored {
            tick(copy, act);
            assert_eq!(copy.state_hash(), unread.state_hash(), "tick {t}, joined");
        }
    }
    assert!(seen > 0);
    assert_eq!(most, Discharge::KEPT);
}

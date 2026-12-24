//! Split has no limit of its own (feedback #68ba9c50): 100 points buy up to 99 rays. Everybody in a
//! full match may buy them, and cast them at the same moment.
use sim::{Act, Level, MatId, MatchInit, MatchMode, SeatId, Sim, Tables, TickInput, WindPreset};
use std::sync::{Arc, OnceLock};

const PLAYERS: u8 = 6;

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

fn rail(emitter: &str, rays: usize) -> String {
    format!("{emitter}{}", " split_ring".repeat(rays - 1))
}

fn crowd(recipe: &str) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(39, &t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    let rock = MatId(
        t.materials
            .iter()
            .position(|m| m.name == "Bedrock")
            .unwrap() as u8,
    );
    init.level = Level::flat(1024, 300);
    for (y, row) in init.level.cells.chunks_mut(1024).enumerate() {
        row.fill(if y >= 200 { rock } else { MatId::AIR });
    }
    init.level.spawns = (0..u16::from(PLAYERS))
        .map(|i| (90 + 168 * i, 199))
        .collect();
    let one = init.seats[0].clone();
    init.seats = (0..PLAYERS)
        .map(|i| {
            let mut seat = one.clone();
            seat.team = sim::TeamId(i);
            let b = &mut seat.spellbook;
            for s in b.spells.iter_mut().chain(&mut b.ultimates) {
                s.0.clear();
            }
            b.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
            seat
        })
        .collect();
    let mut sim = Sim::new(t, &init).unwrap();
    // Past the opening shields.
    for _ in 0..240 {
        sim.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
    }
    sim
}

/// Returns how many rays set out.
fn all_cast(sim: &mut Sim, aim: u16) -> usize {
    let input = TickInput {
        aim,
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..Default::default()
    };
    let mut events = Vec::new();
    sim.tick_multi(&[input; PLAYERS as usize], &mut events);
    let set_out = |e: &&sim::SimEvent| matches!(e, sim::SimEvent::BodySpawned { .. });
    events.iter().filter(set_out).count()
}

fn flying(sim: &Sim) -> Vec<usize> {
    (0..PLAYERS).map(|s| sim.seat_live_bodies(s)).collect()
}

#[test]
fn six_players_who_cast_on_the_same_tick_all_get_every_ray_they_paid_for() {
    for (emitter, rays) in [
        ("ball", 99),
        ("liquid:Water", 98),
        ("gas", 98),
        ("brush:Stone", 97),
    ] {
        // A Fan straight up, so that nothing meets the ground on the first tick.
        let mut sim = crowd(&rail(emitter, rays).replace("split_ring", "split"));
        let set_out = all_cast(&mut sim, 16_384);
        assert_eq!(set_out, rays * usize::from(PLAYERS), "{emitter}");
        // A 97th of a brush stroke is drawn within the tick.
        if emitter != "brush:Stone" {
            assert_eq!(flying(&sim), [rays; PLAYERS as usize], "{emitter}");
        }
    }
}

/// A hundred streams pour at once and the rest take turns. The one that has poured the least goes
/// first, so nobody's jets are always last.
#[test]
fn a_crowds_jets_take_turns_and_all_finish_together() {
    let rays = 98;
    let mut sim = crowd(&rail("liquid:Water", rays));
    all_cast(&mut sim, 8_192);
    let mut done = [None; PLAYERS as usize];
    for tick in 1..600 {
        sim.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
        for (seat, n) in flying(&sim).into_iter().enumerate() {
            if n == 0 {
                done[seat].get_or_insert(tick);
            }
        }
    }
    let done = done.map(|d| d.expect("every jet runs dry"));
    let (first, last) = (done.iter().min().unwrap(), done.iter().max().unwrap());
    assert!(last - first <= 6, "{done:?}");
    // One caster alone is never slowed down: 42 ticks.
    let mut alone = crowd(&rail("liquid:Water", rays));
    let mut inputs = [TickInput::default(); PLAYERS as usize];
    inputs[2].act = Some(Act::Cast {
        slot: 0,
        power: 100,
    });
    alone.tick_multi(&inputs, &mut Vec::new());
    let mut ticks = 0;
    while alone.seat_live_bodies(2) > 0 {
        alone.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
        ticks += 1;
    }
    assert!(ticks <= 43, "{ticks}");
}

/// Somebody may join or come back at the busiest moment.
#[test]
fn a_snapshot_at_the_busiest_moment_fits_and_plays_on_the_same() {
    for (emitter, rays) in [
        ("brush:Stone".to_owned(), 97),
        (format!("brush:Stone{}", " range_up".repeat(30)), 60),
        (format!("brush:Stone{}", " range_up".repeat(60)), 30),
        ("gas element:Oil".to_owned(), 96),
        ("ball bounce bounce element:Oil on_bounce".to_owned(), 90),
    ] {
        let mut sim = crowd(&rail(&emitter, rays));
        all_cast(&mut sim, 8_192);
        let (w, h) = sim.size();
        let cells = usize::from(w) * usize::from(h) * 4;
        let mut most = 0;
        for tick in 0..90 {
            if tick % 6 == 0 {
                let bytes = sim.snapshot();
                most = most.max(bytes.len() - cells);
                let mut copy = Sim::restore(tables(), &bytes).unwrap();
                assert_eq!(copy.state_hash(), sim.state_hash(), "{emitter} {tick}");
                copy.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
                sim.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
                assert_eq!(copy.state_hash(), sim.state_hash(), "{emitter} {tick}");
            } else {
                sim.tick_multi(&[TickInput::default(); PLAYERS as usize], &mut Vec::new());
            }
        }
        println!("{emitter:.24} x{rays}: {most} bytes beside the cells");
        assert!(
            most <= 200 * 1024,
            "{emitter}: {most} bytes beside the cells"
        );
    }
}

/// The Fan keeps its old angles up to five rays, never passes the caster's sides, and the rays
/// stay apart.
#[test]
fn a_fan_widens_to_the_whole_side_and_then_fills_up() {
    let t = tables();
    let spread = |rays: usize| {
        let r = content::starter::recipe(&t, 0, &format!("ball{}", " split".repeat(rays - 1)));
        let mut init = MatchInit::duel(5, &t);
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
        init.level = Level::flat(400, 300);
        init.level.spawns = vec![(200, 150)];
        init.seats[0].spellbook.spells[0] = r.unwrap();
        for s in init.seats[0].spellbook.spells[1..].iter_mut() {
            s.0.clear();
        }
        init.seats[0]
            .spellbook
            .ultimates
            .iter_mut()
            .for_each(|s| s.0.clear());
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let act = Some(Act::Cast {
            slot: 0,
            power: 100,
        });
        sim.tick(
            TickInput {
                act,
                ..Default::default()
            },
            &mut Vec::new(),
        );
        assert_eq!(sim.seat_live_bodies(SeatId(0).0), rays);
        let mut angles: Vec<f64> = sim
            .bodies()
            .iter()
            .map(|b| f64::from(-b.vy).atan2(f64::from(b.vx)).to_degrees())
            .collect();
        angles.sort_by(f64::total_cmp);
        angles.dedup_by(|a, b| (*a - *b).abs() < 0.2);
        assert_eq!(angles.len(), rays, "no two rays fly the same way");
        angles[rays - 1] - angles[0]
    };
    for (rays, degrees) in [(2, 44.0), (5, 80.0), (13, 176.0), (40, 176.0), (92, 176.0)] {
        let wide = spread(rays);
        assert!((wide - degrees).abs() < 3.0, "{rays} rays: {wide:.1}");
    }
}

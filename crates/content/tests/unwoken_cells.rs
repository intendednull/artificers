//! The automaton looks only at cells that something woke. The others may never have anything to do: in
//! these builds the sim runs every visit it leaves out and panics if one did something
//! (`Sim::check_left_out`). Which cells are woken is part of a snapshot, so a sim restored in mid-match,
//! as someone who joins late has it, must go on exactly like the first one.
use std::sync::Arc;

use content::LocalSeat;
use sim::{Act, MatchConfig, MatchMode, Needs, Sim, SimEvent, Tables, TeamId, TickInput};

const RESTORE_EVERY: u32 = 240;

fn tables() -> Arc<Tables> {
    let files = content::load(&content::builtin::files()).unwrap();
    Arc::new(content::compile(&files).unwrap())
}

/// Seats that cast whatever they have in every direction: much sand, fire and water, no plan.
fn play(tables: &Arc<Tables>, map: usize, mode: MatchMode, seats: u8, ticks: u32) {
    let levels = content::builtin::levels().unwrap();
    let (name, level) = &levels[map];
    let books = content::starter::books(tables).unwrap();
    let mut config = MatchConfig::duel();
    config.mode = mode;
    config.gravity = level.meta.gravity().unwrap();
    config.wind = level.meta.wind();
    let locals: Vec<_> = (0..seats.min(level.meta.spawns.len() as u8))
        .map(|i| LocalSeat {
            team: TeamId(i),
            spellbook: books[(usize::from(i) + map) % books.len()].0.clone(),
            skin: None,
        })
        .collect();
    let (start, blobs) = content::local_start(map as u64 + 40, config, level, &locals).unwrap();
    let init = content::resolve(&start, &blobs, tables).unwrap();
    let mut sim = Sim::new(tables.clone(), &init).unwrap();
    let mut twin = Sim::restore(tables.clone(), &sim.snapshot()).unwrap();
    let (mut out, mut twin_out): (Vec<SimEvent>, _) = (Vec::new(), Vec::new());
    let mut casts = 0;
    for t in 0..ticks {
        let input = |seat: u8| {
            let r = sim::rng::rng(77 + map as u64, t, u16::from(seat), 0, 5);
            TickInput {
                buttons: (sim::rng::rng(78, t / 40, u16::from(seat), 0, 5) & 0x07) as u8,
                aim: (r >> 8) as u16 % 36_000,
                act: match r % 40 {
                    0..=6 => Some(Act::Cast {
                        slot: (r % 40) as u8,
                        power: 40 + (r >> 24) as u8 % 60,
                    }),
                    7 if mode != MatchMode::Live => Some(Act::EndTurn),
                    _ => None,
                },
            }
        };
        let inputs: Vec<_> = match sim.needs() {
            Needs::Finished(_) => break,
            Needs::Nothing => vec![TickInput::default()],
            Needs::Input(_) => vec![input(0)],
            Needs::All => (0..locals.len() as u8).map(input).collect(),
        };
        out.clear();
        twin_out.clear();
        if inputs.len() > 1 {
            sim.tick_multi(&inputs, &mut out);
            twin.tick_multi(&inputs, &mut twin_out);
        } else {
            sim.tick(inputs[0], &mut out);
            twin.tick(inputs[0], &mut twin_out);
        }
        casts += out
            .iter()
            .filter(|e| matches!(e, SimEvent::Cast { .. }))
            .count();
        assert_eq!(out, twin_out, "{name}, {mode:?}, tick {t}");
        if t % 16 == 0 {
            assert_eq!(sim.state_hash(), twin.state_hash(), "{name}, tick {t}");
        }
        if t % RESTORE_EVERY == RESTORE_EVERY - 1 {
            assert_eq!(sim.snapshot(), twin.snapshot(), "{name}, tick {t}");
            twin = Sim::restore(tables.clone(), &sim.snapshot()).unwrap();
        }
    }
    assert!(casts >= 4, "{name}, {mode:?}: {casts} casts");
}

/// Every map of `part` (of three, so that they run side by side).
fn maps(part: usize, mode: MatchMode, seats: u8, ticks: u32) {
    let tables = tables();
    let n = content::builtin::levels().unwrap().len();
    for map in (part..n).step_by(3) {
        play(&tables, map, mode, seats, ticks);
    }
}

#[test]
fn live_trials_a() {
    maps(0, MatchMode::Live, 6, 1_500);
}
#[test]
fn live_trials_b() {
    maps(1, MatchMode::Live, 6, 1_500);
}
#[test]
fn live_trials_c() {
    maps(2, MatchMode::Live, 6, 1_500);
}
#[test]
fn turns_a() {
    maps(0, MatchConfig::duel().mode, 4, 2_400);
}
#[test]
fn turns_b() {
    maps(1, MatchConfig::duel().mode, 4, 2_400);
}
#[test]
fn turns_c() {
    maps(2, MatchConfig::duel().mode, 4, 2_400);
}

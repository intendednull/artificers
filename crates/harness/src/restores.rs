//! Whether a match can be restored from its own snapshot at any moment, and then goes on the same: what
//! someone who joins late, or comes back after a desync, depends on. `Sim::restore` trusts nobody, so a
//! check that is a little too strict refuses what the game itself made.
use std::sync::Arc;

use agent::BotKind::{Easy, Tactical};
use sim::{Act, Needs, RestoreError, Sim, Tables, TickInput};

use crate::play::{MatchSpec, SeatKind};

/// Ticks that a restored sim plays beside the first one.
const BESIDE: u32 = 20;

#[derive(Clone, Debug, Default)]
pub struct Restores {
    pub tried: u32,
    /// Ticks at which the match's own snapshot was refused.
    pub refused: Vec<(u32, RestoreError)>,
    /// Ticks from which the restored match went on differently.
    pub strayed: Vec<u32>,
}

/// Bots of both kinds on `map`, each with another ready-made book. `n` is the seed and shifts both.
pub fn spec(map: &str, seats: usize, n: u64) -> Result<MatchSpec, String> {
    let (tables, _) = crate::play::content()?;
    let books = content::starter::books(&tables)?;
    let kind = |i: usize| if i.is_multiple_of(2) { Tactical } else { Easy };
    let mut spec = MatchSpec::duel(map, 5_000 + n, SeatKind::Pass, SeatKind::Pass);
    let at = |i: usize| i + n as usize;
    spec.seats = (0..seats).map(|i| SeatKind::Bot(kind(at(i)))).collect();
    spec.books = (0..seats)
        .map(|i| Some(books[at(i) % books.len()].0.name.clone()))
        .collect();
    Ok(spec)
}

/// Plays `spec` between its bots to the end and tries a restore every `every` ticks.
pub fn play(spec: &MatchSpec, live: bool, every: u32) -> Result<Restores, String> {
    let (tables, _) = crate::play::content()?;
    let mut found = Restores::default();
    let mut see = |sim: &Sim| {
        if sim.tick_count().is_multiple_of(every) {
            found.look(&tables, sim);
        }
        true
    };
    if live {
        crate::live::run_live(spec, |sim, _| see(sim))?;
    } else {
        crate::play::run(spec, |sim, _, _| see(sim))?;
    }
    Ok(found)
}

impl Restores {
    fn look(&mut self, tables: &Arc<Tables>, sim: &Sim) {
        let tick = sim.tick_count();
        self.tried += 1;
        let mut again = match Sim::restore(tables.clone(), &sim.snapshot()) {
            Ok(sim) => sim,
            Err(e) => return self.refused.push((tick, e)),
        };
        let (mut first, seats) = (sim.clone(), sim.artificers().len().clamp(1, 6));
        let (mut out, mut other) = (Vec::new(), Vec::new());
        for t in 0..BESIDE {
            // Everyone casts something, so that there is something to differ in.
            let act = t.is_multiple_of(7).then_some(Act::Cast {
                slot: (t / 7 + tick) as u8 % 7,
                power: 80,
            });
            let input = TickInput {
                buttons: (t % 3) as u8,
                aim: (tick.wrapping_mul(977) + t * 911) as u16,
                act,
            };
            let inputs = match first.needs() {
                Needs::Finished(_) => break,
                Needs::All => vec![input; seats],
                Needs::Input(_) => vec![input],
                Needs::Nothing => vec![TickInput::default()],
            };
            for (sim, out) in [(&mut first, &mut out), (&mut again, &mut other)] {
                if inputs.len() > 1 {
                    sim.tick_multi(&inputs, out);
                } else {
                    sim.tick(inputs[0], out);
                }
            }
        }
        if out != other || first.state_hash() != again.state_hash() {
            self.strayed.push(tick);
        }
    }
}

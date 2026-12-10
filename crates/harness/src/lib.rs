//! Headless match runner, replay tools, invariants and UI walker behind the `sp` CLI (tech §5.4).
//!
//! No Bevy. `net` only behind the `online` feature, `tokio`/`reqwest` only behind `llm`, so the
//! default build also compiles to `wasm32-wasip1` for the cross-target determinism gate (INV-2).
//!
//! # Status (U0)
//!
//! Only [`hash_trail`]: a fixed synthetic match whose per-tick hashes CI compares between native
//! and `wasm32-wasip1` until the golden replay corpus exists. Track E fills the rest.

use std::sync::Arc;

use sim::{
    Act, Level, MatchConfig, MatchInit, Needs, SeatInit, Sim, Spellbook, Tables, TickInput,
    TombstoneMask, UtilityId, WandRef,
};

/// Runs a synthetic match for `ticks` ticks and returns `(tick, state_hash)` every `every` ticks
/// (and after the last tick). Inputs are derived from `seed` with the sim's own stateless rng,
/// so the trail is a pure function of `(seed, ticks, every)` and the build.
pub fn hash_trail(seed: u64, ticks: u32, every: u32) -> Vec<(u32, u64)> {
    let every = every.max(1);
    let book = Spellbook {
        name: "Synthetic".into(),
        wands: [
            WandRef(vec![]),
            WandRef(vec![]),
            WandRef(vec![]),
            WandRef(vec![]),
        ],
        swift: UtilityId(0),
    };
    let seat = SeatInit {
        spellbook: book,
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed,
        config: MatchConfig::duel(),
        level: Level::flat(512, 288),
        seats: vec![seat.clone(), seat],
    };
    let Ok(mut sim) = Sim::new(Arc::new(Tables::minimal()), &init) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut trail = Vec::new();
    for t in 0..ticks {
        let input = match sim.needs() {
            Needs::Input(_) => synthetic_input(seed, t),
            Needs::Nothing => TickInput::default(),
            Needs::Finished(_) => break,
        };
        sim.tick(input, &mut out);
        out.clear();
        let done = sim.tick_count();
        if done % every == 0 || t + 1 == ticks {
            trail.push((done, sim.state_hash()));
        }
    }
    trail
}

fn synthetic_input(seed: u64, tick: u32) -> TickInput {
    let r = sim::rng::rng(seed ^ 0x5350_4841_5348, tick, 0, 0, 0);
    let act = match r >> 28 {
        0 => Some(Act::Cast {
            wand: (r & 3) as u8,
            power: ((r >> 8) % 100 + 1) as u8,
            overcast: r & 4 != 0,
        }),
        1 => Some(Act::Swift {
            power: ((r >> 8) % 100 + 1) as u8,
        }),
        2 => Some(Act::EndTurn),
        _ => None,
    };
    TickInput {
        buttons: (r & 0x1F) as u8,
        aim: (r >> 12) as u16,
        act,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn trail_is_reproducible_and_seed_dependent() {
        let a = super::hash_trail(1, 300, 60);
        assert_eq!(a.len(), 5);
        assert_eq!(a, super::hash_trail(1, 300, 60));
        assert_ne!(a, super::hash_trail(2, 300, 60));
    }
}

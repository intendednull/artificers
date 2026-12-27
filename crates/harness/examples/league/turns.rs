//! What each script did with its turns and why: `[turn, seat, what, shortcut, why]`.
//!
//! `what` is the job of the shortcut it cast (`shot`, `move`, `wall`, `trap`), or `walk` or `pass`. `why` is the
//! rule that led to it, see [`agent::Thought`]. A script that fires blind and a built-in bot give none.
use super::{Entry, Pilot};
use serde_json::{Value, json};
use std::time::Duration;

pub struct Log {
    pub rows: Vec<Value>,
    open: Option<Open>,
    times: bool,
}

struct Open {
    turn: u32,
    seat: usize,
    cast: Option<u8>,
    thinking: Duration,
}

impl Log {
    /// With `times`, each row ends with the longest single tick of thinking in milliseconds. That differs from
    /// run to run, so a scored log never has it.
    pub fn new(times: bool) -> Self {
        Log {
            rows: Vec::new(),
            open: None,
            times,
        }
    }

    /// `seat` is asked for the first time in `turn`, counted from 0.
    pub fn open(&mut self, turn: u32, seat: usize) {
        self.open = Some(Open {
            turn,
            seat,
            cast: None,
            thinking: Duration::ZERO,
        });
    }

    pub fn cast(&mut self, slot: u8) {
        if let Some(open) = &mut self.open {
            open.cast = Some(slot);
        }
    }

    pub fn thought_for(&mut self, time: Duration) {
        if let Some(open) = &mut self.open {
            open.thinking = open.thinking.max(time);
        }
    }

    /// The turn is over. Call it before the next seat is asked, while the pilot still remembers.
    pub fn close(&mut self, pilots: &[Pilot], players: &[&Entry]) {
        let Some(open) = self.open.take() else {
            return;
        };
        let thought = match &pilots[open.seat] {
            Pilot::Script(p) => p.thought(),
            _ => None,
        };
        let what = match open.cast {
            Some(slot) => players[open.seat].script.job(slot),
            None if thought.is_some_and(|t| t.moves) => "walk",
            None => "pass",
        };
        let mut row = json!([
            open.turn + 1,
            open.seat,
            what,
            open.cast.map(|slot| slot + 1),
            thought.map(|t| t.why)
        ]);
        if self.times
            && let Some(row) = row.as_array_mut()
        {
            row.push(json!(open.thinking.as_millis() as u64));
        }
        self.rows.push(row);
    }
}

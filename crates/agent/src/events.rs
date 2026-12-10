//! The observation's `events` (tech §5.2): sim events turned into short lines, numbered so each
//! seat can be shown only what happened since its last observation.
//!
//! Noise is dropped (footsteps, landings, body spawns, stain gauge ticks) and damage is summed
//! per wizard and kind within a turn, so a burning wizard reads as `T8 W1 took 12 Burn` rather
//! than twelve lines.

use sim::{DamageKind, Outcome, SimEvent, Tables, TurnPhase, WizardId};

use crate::{decideg_from_angle, team_label, wizard_label};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    turn: u32,
    text: String,
    /// For merging damage lines within a turn.
    damage: Option<(WizardId, DamageKind, u32)>,
}

/// An append-only log of agent-facing event lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventLog {
    entries: Vec<Entry>,
    /// Turn the last events belonged to (the sim's 0-based turn counter).
    turn: u32,
}

impl EventLog {
    pub fn new() -> EventLog {
        EventLog::default()
    }

    /// Number of lines so far; a cursor for [`EventLog::since`].
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Lines from `cursor` on. Damage lines may still grow while their turn lasts.
    pub fn since(&self, cursor: usize) -> Vec<String> {
        self.entries
            .iter()
            .skip(cursor)
            .map(|e| e.text.clone())
            .collect()
    }

    /// Appends the events of one tick. `turn` is `sim.turn().turn` before the tick.
    pub fn push(&mut self, tables: &Tables, turn: u32, events: &[SimEvent]) {
        self.turn = self.turn.max(turn);
        for ev in events {
            self.push_one(tables, ev);
        }
    }

    fn line(&mut self, text: String) {
        self.entries.push(Entry {
            turn: self.turn,
            text,
            damage: None,
        });
    }

    fn push_one(&mut self, tables: &Tables, ev: &SimEvent) {
        let t = self.turn + 1; // shown 1-based, as the observation's `turn`
        let mat = |m: sim::MatId| {
            tables
                .mat(m)
                .map_or_else(|| format!("Mat{}", m.0), |p| p.name.clone())
        };
        match *ev {
            SimEvent::PhaseChanged { phase, turn, .. } => {
                self.turn = turn;
                if phase == TurnPhase::Chaos {
                    self.line(format!("T{} chaos resolves", turn + 1));
                }
            }
            SimEvent::WindChanged { wind } => {
                self.line(format!("T{t} wind now {:+.2}", f64::from(wind) / 100.0));
            }
            SimEvent::TurnBegan { wizard, .. } => {
                self.line(format!("T{t} {} to act", wizard_label(wizard)));
            }
            SimEvent::InputRejected { reason, .. } => {
                self.line(format!(
                    "T{t} input rejected: {}",
                    crate::action::reject_text(reason)
                ));
            }
            SimEvent::Cast {
                wizard,
                wand,
                aim,
                power,
                overcast,
            } => {
                self.line(format!(
                    "T{t} {} cast wand {} at {:.1}° power {}%{}",
                    wizard_label(wizard),
                    wand + 1,
                    f64::from(decideg_from_angle(aim)) / 10.0,
                    power,
                    if overcast { " (overcast)" } else { "" }
                ));
            }
            SimEvent::SwiftCast { wizard, .. } => {
                self.line(format!(
                    "T{t} {} used the swift utility",
                    wizard_label(wizard)
                ));
            }
            SimEvent::Impact { at, mat: m, .. } => {
                self.line(format!("T{t} impact [{}, {}] on {}", at.x, at.y, mat(m)));
            }
            SimEvent::Explosion { at, radius } => {
                self.line(format!("T{t} explosion r{radius} at [{}, {}]", at.x, at.y));
            }
            SimEvent::Damage {
                wizard,
                amount,
                kind,
                ..
            } => {
                let turn = self.turn;
                let open = self
                    .entries
                    .iter_mut()
                    .rev()
                    .take_while(|e| e.turn == turn)
                    .find(|e| e.damage.is_some_and(|(w, k, _)| w == wizard && k == kind));
                match open {
                    Some(e) => {
                        let total = e.damage.map_or(0, |d| d.2) + u32::from(amount);
                        e.damage = Some((wizard, kind, total));
                        e.text = format!("T{t} {} took {total} {kind:?}", wizard_label(wizard));
                    }
                    None => self.entries.push(Entry {
                        turn,
                        text: format!("T{t} {} took {amount} {kind:?}", wizard_label(wizard)),
                        damage: Some((wizard, kind, u32::from(amount))),
                    }),
                }
            }
            SimEvent::StatusApplied { wizard, status } => {
                let name = tables
                    .statuses
                    .get(usize::from(status))
                    .map_or_else(|| format!("status {status}"), |s| format!("{:?}", s.kind));
                // A gauge hovering at its threshold re-applies every tick: say it once a turn.
                let text = format!("T{t} {} is now {name}", wizard_label(wizard));
                let turn = self.turn;
                if !self
                    .entries
                    .iter()
                    .rev()
                    .take_while(|e| e.turn == turn)
                    .any(|e| e.text == text)
                {
                    self.line(text);
                }
            }
            SimEvent::Knockout { wizard, at } => {
                self.line(format!(
                    "T{t} {} knocked out at [{}, {}]",
                    wizard_label(wizard),
                    at.x,
                    at.y
                ));
            }
            SimEvent::RingOut { wizard, at } => {
                self.line(format!(
                    "T{t} {} rang out at [{}, {}]",
                    wizard_label(wizard),
                    at.x,
                    at.y
                ));
            }
            SimEvent::SuddenDeath { round } => {
                self.line(format!("T{t} sudden death begins (round {round})"));
            }
            SimEvent::MatchEnded { outcome } => {
                self.line(match outcome {
                    Outcome::Win(team) => {
                        format!("T{t} match over: team {} wins", team_label(team))
                    }
                    Outcome::Draw => format!("T{t} match over: draw"),
                });
            }
            SimEvent::BodySpawned { .. }
            | SimEvent::StainChanged { .. }
            | SimEvent::Footstep { .. }
            | SimEvent::Landed { .. } => {}
        }
    }
}

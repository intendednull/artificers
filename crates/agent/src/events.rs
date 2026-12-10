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
    /// For merging damage lines within a turn: wizard, label, total.
    damage: Option<(WizardId, &'static str, u32)>,
    /// For merging chain explosions within a turn: count, radius range, bbox.
    chain: Option<Chain>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chain {
    n: u32,
    r: (u16, u16),
    lo: (i32, i32),
    hi: (i32, i32),
}

/// What a tick's events say about its impacts and landings, for labelling.
struct TickCtx {
    landed: Vec<WizardId>,
    /// Projectile impacts this tick (`Impact` events).
    impacts: Vec<sim::Px>,
    /// Direct-hit damage this tick: the wizard and where it stood.
    hits: Vec<(WizardId, sim::Px)>,
}

fn damage_label(kind: DamageKind, wizard: WizardId, ctx: &TickCtx) -> &'static str {
    match kind {
        DamageKind::Impact if ctx.landed.contains(&wizard) => {
            "Fall (landed after a drop over 70 px)"
        }
        DamageKind::Impact if ctx.impacts.is_empty() => "Slam (hit a wall fast)",
        DamageKind::Impact => "Hit (direct hit)",
        DamageKind::Blast => "Blast",
        DamageKind::Burn => "Burn",
        DamageKind::Corrode => "Corrode",
        DamageKind::Shock => "Shock",
        DamageKind::Choke => "Choke",
        DamageKind::Backfire => "Backfire (overcast)",
    }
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
        let mut ctx = TickCtx {
            landed: Vec::new(),
            impacts: Vec::new(),
            hits: Vec::new(),
        };
        for ev in events {
            match *ev {
                SimEvent::Landed { wizard, .. } => ctx.landed.push(wizard),
                SimEvent::Impact { at, .. } => ctx.impacts.push(at),
                _ => {}
            }
        }
        for ev in events {
            if let SimEvent::Damage {
                wizard,
                kind: DamageKind::Impact,
                at,
                ..
            } = *ev
                && !ctx.landed.contains(&wizard)
            {
                ctx.hits.push((wizard, at));
            }
        }
        for ev in events {
            self.push_one(tables, ev, &ctx);
        }
    }

    /// Appends a line the caller composed (the harness's movement and settle summaries).
    pub fn note(&mut self, turn: u32, text: String) {
        self.turn = self.turn.max(turn);
        self.line(text);
    }

    fn line(&mut self, text: String) {
        self.entries.push(Entry {
            turn: self.turn,
            text,
            damage: None,
            chain: None,
        });
    }

    fn push_one(&mut self, tables: &Tables, ev: &SimEvent, ctx: &TickCtx) {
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
            SimEvent::SwiftCast { wizard, utility } => {
                let name = tables
                    .utilities
                    .get(usize::from(utility))
                    .map_or("a swift utility", |u| u.id.as_str());
                self.line(format!("T{t} {} used swift {name}", wizard_label(wizard)));
            }
            SimEvent::Impact { at, mat: m, .. } => {
                // A direct hit names the wizard, not the cell behind it.
                let hit = ctx
                    .hits
                    .iter()
                    .filter(|(_, p)| (p.x - at.x).abs() <= 12 && (p.y - at.y).abs() <= 16)
                    .map(|(w, _)| wizard_label(*w))
                    .next();
                match hit {
                    Some(w) => self.line(format!("T{t} impact [{}, {}] on {w}", at.x, at.y)),
                    None => self.line(format!("T{t} impact [{}, {}] on {}", at.x, at.y, mat(m))),
                }
            }
            SimEvent::Explosion { at, radius } if ctx.impacts.is_empty() => {
                // No projectile ended this tick: a reaction (gunpowder, gas, oil fire) or a fuse.
                let turn = self.turn;
                let open = self
                    .entries
                    .iter_mut()
                    .rev()
                    .take_while(|e| e.turn == turn)
                    .find(|e| e.chain.is_some());
                let c = match open.as_ref().and_then(|e| e.chain) {
                    Some(c) => Chain {
                        n: c.n + 1,
                        r: (c.r.0.min(radius), c.r.1.max(radius)),
                        lo: (c.lo.0.min(at.x), c.lo.1.min(at.y)),
                        hi: (c.hi.0.max(at.x), c.hi.1.max(at.y)),
                    },
                    None => Chain {
                        n: 1,
                        r: (radius, radius),
                        lo: (at.x, at.y),
                        hi: (at.x, at.y),
                    },
                };
                let r = if c.r.0 == c.r.1 {
                    format!("r{}", c.r.0)
                } else {
                    format!("r{}-{}", c.r.0, c.r.1)
                };
                let text = if c.n == 1 {
                    format!(
                        "T{t} explosion {r} at [{}, {}] (chain reaction: explosive material set off \
                         by fire, sparks or a blast, or a fuse)",
                        at.x, at.y
                    )
                } else {
                    format!(
                        "T{t} {} chain explosions {r} between [{}, {}] and [{}, {}] (explosive \
                         material set off by fire, sparks or a blast)",
                        c.n, c.lo.0, c.lo.1, c.hi.0, c.hi.1
                    )
                };
                match open {
                    Some(e) => {
                        e.chain = Some(c);
                        e.text = text;
                    }
                    None => self.entries.push(Entry {
                        turn,
                        text,
                        damage: None,
                        chain: Some(c),
                    }),
                }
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
                let kind = damage_label(kind, wizard, ctx);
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
                        e.text = format!("T{t} {} took {total} {kind}", wizard_label(wizard));
                    }
                    None => self.entries.push(Entry {
                        turn,
                        text: format!("T{t} {} took {amount} {kind}", wizard_label(wizard)),
                        damage: Some((wizard, kind, u32::from(amount))),
                        chain: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{BodyId, MatId, Px};

    fn tables() -> Tables {
        Tables::minimal()
    }

    #[test]
    fn direct_hits_name_the_wizard_and_falls_say_so() {
        let t = tables();
        let mut log = EventLog::new();
        let w2 = WizardId(1);
        let at = Px { x: 100, y: 50 };
        log.push(
            &t,
            0,
            &[
                SimEvent::Damage {
                    wizard: w2,
                    amount: 12,
                    kind: DamageKind::Impact,
                    at,
                },
                SimEvent::Impact {
                    body: BodyId(3),
                    at: Px { x: 104, y: 52 },
                    mat: MatId::AIR,
                },
            ],
        );
        log.push(
            &t,
            0,
            &[
                SimEvent::Landed {
                    wizard: w2,
                    mat: MatId::AIR,
                    at,
                    speed: 900,
                },
                SimEvent::Damage {
                    wizard: w2,
                    amount: 9,
                    kind: DamageKind::Impact,
                    at,
                },
            ],
        );
        let lines = log.since(0);
        assert!(
            lines.iter().any(|l| l == "T1 impact [104, 52] on W2"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("W2 took 12 Hit")),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("W2 took 9 Fall")),
            "{lines:?}"
        );
    }

    #[test]
    fn chain_explosions_merge_with_a_cause() {
        let t = tables();
        let mut log = EventLog::new();
        for k in 0..10 {
            log.push(
                &t,
                4,
                &[SimEvent::Explosion {
                    at: Px { x: 10 + k, y: 20 },
                    radius: 4,
                }],
            );
        }
        let lines = log.since(0);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("T5 10 chain explosions r4 between [10, 20] and [19, 20]"));
    }
}

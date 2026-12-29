//! The observation's `events` (tech §5.2): sim events turned into short lines, numbered so each
//! seat can be shown only what happened since its last observation.
//!
//! Noise is dropped (footsteps, landings, body spawns, stain gauge ticks) and damage is summed
//! per artificer and kind within a turn, so a burning artificer reads as `T8 W1 took 12 Burn` rather
//! than twelve lines.

use sim::tables::UtilityKind;
use sim::{ArtificerId, DamageCause, DamageKind, Outcome, SeatId, SimEvent, Tables, TurnPhase};

use crate::{artificer_label, decideg_from_angle, team_label};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    turn: u32,
    text: String,
    /// For merging damage lines within a turn: artificer, label, total.
    damage: Option<(ArtificerId, String, u32)>,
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
    /// Unmatched projectile impacts this tick (`Impact` events). Each impact matches at most one
    /// primary `Explosion` (within 2 px); additional explosions on the same tick (crater
    /// gunpowder secondaries) group as chain explosions (Q4-7).
    impacts: Vec<sim::Px>,
    /// Direct-hit or lightning-arc damage this tick: the artificer and where it stood.
    hits: Vec<(ArtificerId, sim::Px)>,
    /// Whether a primary cast occurred this tick (distinguishes instant rays/drills from mines).
    cast_this_tick: bool,
    /// Whether the most recent `Explosion` in this tick was a chain explosion (Q4-7).
    in_chain_blast: bool,
}

/// `Burn (contact: Lava)`, `Blast (chain reaction)`, `Hit (by seat 2)`: the damage kind and
/// its cause from the sim (`by: None` is the environment).
fn damage_label(
    tables: &Tables,
    kind: DamageKind,
    cause: DamageCause,
    by: Option<SeatId>,
    chain_blast: bool,
) -> String {
    let who = || {
        by.map_or("environment".to_string(), |s| {
            format!("by seat {}", s.0 + 1)
        })
    };
    let why = match cause {
        DamageCause::Hit => format!("direct hit, {}", who()),
        DamageCause::Blast if by.is_none() => "chain reaction blast".into(),
        DamageCause::Blast if chain_blast => format!("chain reaction blast, {}", who()),
        DamageCause::Blast => format!("blast, {}", who()),
        DamageCause::Arc => format!("lightning arc, {}", who()),
        DamageCause::Status { stain } => {
            format!("{} status", crate::obs::stain_name(usize::from(stain)))
        }
        DamageCause::Inferno => "Inferno: fire on an Oiled coat".into(),
        DamageCause::Contact { mat } => format!(
            "touching {}",
            tables
                .mat(mat)
                .map_or_else(|| format!("Mat{}", mat.0), |p| p.name.clone())
        ),
        DamageCause::Storm => "the Storm".into(),
        DamageCause::Tide => "lava tide".into(),
        DamageCause::Fall => "fall".into(),
        DamageCause::Crush => "crushed by falling scenery".into(),
        DamageCause::Slam => "slammed into a wall".into(),
    };
    format!("{kind:?} ({why})")
}

/// What a swift utility does, in a few words (the event has no aim; the caster's step report
/// does).
pub fn utility_effect(tables: &Tables, u: &sim::tables::UtilityProps) -> String {
    let r = u.range;
    match u.kind {
        UtilityKind::Blink => format!("teleports up to {r} px along its aim"),
        UtilityKind::Bridge => format!(
            "paints a {r} x 5 px {} plank along its aim",
            u.material
                .and_then(|m| tables.mat(m))
                .map_or("solid", |p| p.name.as_str())
        ),
        UtilityKind::Grapple => {
            format!("reels the caster up to {r} px towards the first surface along its aim")
        }
        UtilityKind::Gust => format!(
            "a 60-degree cone {r} px long along its aim: shoves artificers and shots, clears gas, \
             fans flames, pushes liquid"
        ),
        UtilityKind::Cleanse => format!(
            "splashes {r} Water cells over the caster: washes off Burning, Oiled, Corroding and \
             Slimed, leaves it Wet"
        ),
    }
}

/// An append-only log of agent-facing event lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventLog {
    entries: Vec<Entry>,
    /// Indexed by artificer ID, then by zero-based spell slot.
    ultimates: Vec<[bool; sim::SLOTS]>,
    /// Turn the last events belonged to (the sim's 0-based turn counter).
    turn: u32,
    /// Round of the last `round … begins` line.
    round: u16,
}

impl EventLog {
    /// Without match context, casts omit the optional Ultimate annotation.
    pub fn new() -> EventLog {
        EventLog::default()
    }

    /// Precompute earned power from the resolved books. As in `Sim::new`, artificer IDs
    /// are assigned in seat order, with every artificer on a seat sharing its spellbook.
    pub fn for_match(tables: &Tables, init: &sim::MatchInit) -> EventLog {
        let mut log = Self::new();
        for seat in &init.seats {
            let power =
                std::array::from_fn(|i| crate::aim::is_ultimate(tables, &seat.spellbook, i as u8));
            log.ultimates
                .extend(std::iter::repeat_n(power, usize::from(seat.artificers)));
        }
        log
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
            impacts: Vec::new(),
            hits: Vec::new(),
            cast_this_tick: false,
            in_chain_blast: false,
        };
        for ev in events {
            match *ev {
                SimEvent::Impact { at, .. } => ctx.impacts.push(at),
                SimEvent::Damage {
                    artificer,
                    cause: DamageCause::Hit | DamageCause::Arc,
                    at,
                    ..
                } => ctx.hits.push((artificer, at)),
                SimEvent::Cast { .. } => ctx.cast_this_tick = true,
                _ => {}
            }
        }
        // QA3 R2: at a turn boundary (`end_turn` -> `begin_turn`), the sim emits the new turn's
        // `WindChanged` and turn-start `Damage { cause: Status }` (and any KO from it) *before*
        // `PhaseChanged { phase: TurnIntro, turn: next_turn, round }`. Process `PhaseChanged`
        // ahead of those begin-turn events so they print under the new turn's tag (and after
        // `round N begins`).
        if let Some(intro_idx) = events.iter().position(|e| {
            matches!(
                e,
                SimEvent::PhaseChanged {
                    phase: TurnPhase::TurnIntro,
                    ..
                }
            )
        }) {
            let begin_idx = events[..intro_idx]
                .iter()
                .position(|e| {
                    matches!(
                        e,
                        SimEvent::WindChanged { .. }
                            | SimEvent::Damage {
                                cause: DamageCause::Status { .. },
                                ..
                            }
                    )
                })
                .unwrap_or(intro_idx);
            for ev in &events[..begin_idx] {
                self.push_one(tables, ev, &mut ctx);
            }
            self.push_one(tables, &events[intro_idx], &mut ctx);
            for ev in &events[begin_idx..intro_idx] {
                self.push_one(tables, ev, &mut ctx);
            }
            for ev in &events[intro_idx + 1..] {
                self.push_one(tables, ev, &mut ctx);
            }
            return;
        }
        for ev in events {
            self.push_one(tables, ev, &mut ctx);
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

    fn push_one(&mut self, tables: &Tables, ev: &SimEvent, ctx: &mut TickCtx) {
        let t = self.turn + 1; // shown 1-based, as the observation's `turn`
        let mat = |m: sim::MatId| {
            tables
                .mat(m)
                .map_or_else(|| format!("Mat{}", m.0), |p| p.name.clone())
        };
        match *ev {
            SimEvent::PhaseChanged { phase, turn, round } => {
                self.turn = turn;
                if round > self.round {
                    self.round = round;
                    self.line(format!("T{} round {round} begins", turn + 1));
                }
                if phase == TurnPhase::Chaos {
                    self.line(format!("T{} chaos resolves", turn + 1));
                }
            }
            SimEvent::WindChanged { wind } => {
                self.line(format!("T{t} wind now {:+.2}", f64::from(wind) / 100.0));
            }
            SimEvent::TurnBegan { artificer, .. } => {
                self.line(format!("T{t} {} to act", artificer_label(artificer)));
            }
            SimEvent::InputRejected { reason, .. } => {
                self.line(format!(
                    "T{t} input rejected: {}",
                    crate::action::reject_text(reason)
                ));
            }
            SimEvent::Cast {
                artificer,
                slot,
                aim,
                power,
            } => {
                let ult = if self
                    .ultimates
                    .get(usize::from(artificer.0))
                    .and_then(|slots| slots.get(usize::from(slot)))
                    .copied()
                    .unwrap_or(false)
                {
                    " (Ultimate)"
                } else {
                    ""
                };
                self.line(format!(
                    "T{t} {} cast spell {}{ult} at {:.1}° power {}%",
                    artificer_label(artificer),
                    slot + 1,
                    f64::from(decideg_from_angle(aim)) / 10.0,
                    power
                ));
            }
            SimEvent::SwiftCast { artificer, utility } => {
                let text = match tables.utilities.get(usize::from(utility)) {
                    Some(u) => format!("{} ({})", u.id, utility_effect(tables, u)),
                    None => "a swift utility".into(),
                };
                self.line(format!(
                    "T{t} {} used swift {text}",
                    artificer_label(artificer)
                ));
            }
            SimEvent::Impact { at, mat: m, .. } => {
                // A direct hit (projectile or lightning arc) names the artificer, not the cell behind it.
                let hit = ctx
                    .hits
                    .iter()
                    .filter(|(_, p)| (p.x - at.x).abs() <= 12 && (p.y - at.y).abs() <= 16)
                    .map(|(w, _)| artificer_label(*w))
                    .next();
                match hit {
                    Some(w) => self.line(format!("T{t} impact [{}, {}] on {w}", at.x, at.y)),
                    None if m == sim::MatId::AIR && ctx.cast_this_tick => {
                        if at.y == 0 {
                            self.line(format!(
                                "T{t} ray left the map at [{}, {}] (no hit)",
                                at.x, at.y
                            ))
                        } else {
                            self.line(format!("T{t} ray ended at [{}, {}] (no hit)", at.x, at.y))
                        }
                    }
                    None if m == sim::MatId::AIR => {
                        self.line(format!("T{t} shot stopped at [{}, {}]", at.x, at.y))
                    }
                    None => self.line(format!("T{t} impact [{}, {}] on {}", at.x, at.y, mat(m))),
                }
            }
            SimEvent::Explosion { at, radius } => {
                // Q4-7: each projectile impact matches at most one primary explosion (within 2 px).
                // Any additional explosion on the same tick (crater gunpowder secondaries) or on a
                // tick with no impact groups into the turn's chain-explosion summary.
                if let Some(idx) = ctx
                    .impacts
                    .iter()
                    .position(|p| (p.x - at.x).abs() <= 2 && (p.y - at.y).abs() <= 2)
                {
                    ctx.impacts.remove(idx);
                    ctx.in_chain_blast = false;
                    self.line(format!("T{t} explosion r{radius} at [{}, {}]", at.x, at.y));
                    return;
                }
                ctx.in_chain_blast = true;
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
            SimEvent::Damage {
                artificer,
                amount,
                kind,
                cause,
                by,
                ..
            } => {
                let kind = damage_label(tables, kind, cause, by, ctx.in_chain_blast);
                let turn = self.turn;
                let open = self
                    .entries
                    .iter_mut()
                    .rev()
                    .take_while(|e| e.turn == turn)
                    .find(|e| {
                        e.damage
                            .as_ref()
                            .is_some_and(|(w, k, _)| *w == artificer && *k == kind)
                    });
                match open {
                    Some(e) => {
                        let total = e.damage.as_ref().map_or(0, |d| d.2) + u32::from(amount);
                        e.text = format!("T{t} {} took {total} {kind}", artificer_label(artificer));
                        e.damage = Some((artificer, kind, total));
                    }
                    None => self.entries.push(Entry {
                        turn,
                        text: format!("T{t} {} took {amount} {kind}", artificer_label(artificer)),
                        damage: Some((artificer, kind, u32::from(amount))),
                        chain: None,
                    }),
                }
            }
            SimEvent::StatusApplied { artificer, status } => {
                let name = tables
                    .statuses
                    .get(usize::from(status))
                    .map_or_else(|| format!("status {status}"), |s| format!("{:?}", s.kind));
                // A gauge hovering at its threshold re-applies every tick: say it once a turn.
                let text = format!("T{t} {} is now {name}", artificer_label(artificer));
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
            SimEvent::Knockout { artificer, at } => {
                self.line(format!(
                    "T{t} {} knocked out at [{}, {}]",
                    artificer_label(artificer),
                    at.x,
                    at.y
                ));
            }
            SimEvent::RingOut { artificer, at } => {
                self.line(format!(
                    "T{t} {} rang out at [{}, {}]",
                    artificer_label(artificer),
                    at.x,
                    at.y
                ));
            }
            SimEvent::LifeTaken {
                artificer, from, ..
            } => {
                self.line(format!(
                    "T{t} {} took a life from {}",
                    artificer_label(artificer),
                    artificer_label(from)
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
            | SimEvent::Landed { .. }
            | SimEvent::Stamp { .. }
            | SimEvent::SupportLost { .. }
            | SimEvent::Respawned { .. } => {}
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
    fn direct_hits_name_the_artificer_and_falls_say_so() {
        let t = tables();
        let mut log = EventLog::new();
        let w2 = ArtificerId(1);
        let at = Px { x: 100, y: 50 };
        log.push(
            &t,
            0,
            &[
                SimEvent::Damage {
                    artificer: w2,
                    amount: 12,
                    kind: DamageKind::Impact,
                    at,
                    cause: DamageCause::Hit,
                    by: Some(SeatId(0)),
                    ticked: false,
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
                    artificer: w2,
                    mat: MatId::AIR,
                    at,
                    speed: 900,
                },
                SimEvent::Damage {
                    artificer: w2,
                    amount: 9,
                    kind: DamageKind::Impact,
                    at,
                    cause: DamageCause::Fall,
                    by: None,
                    ticked: false,
                },
            ],
        );
        let lines = log.since(0);
        assert!(
            lines.iter().any(|l| l == "T1 impact [104, 52] on W2"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T1 W2 took 12 Impact (direct hit, by seat 1)"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l == "T1 W2 took 9 Impact (fall)"),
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

    #[test]
    fn turn_start_status_damage_carries_new_turn_tag_after_round_begins() {
        let t = tables();
        let mut log = EventLog::new();
        log.push(
            &t,
            1,
            &[
                SimEvent::WindChanged { wind: -12 },
                SimEvent::Damage {
                    artificer: ArtificerId(1),
                    amount: 10,
                    kind: DamageKind::Burn,
                    at: Px { x: 400, y: 122 },
                    cause: DamageCause::Status { stain: 2 },
                    by: None,
                    ticked: false,
                },
                SimEvent::PhaseChanged {
                    phase: TurnPhase::TurnIntro,
                    turn: 2,
                    round: 2,
                },
                SimEvent::TurnBegan {
                    seat: SeatId(1),
                    artificer: ArtificerId(1),
                },
            ],
        );
        let lines = log.since(0);
        assert_eq!(
            lines,
            vec![
                "T3 round 2 begins",
                "T3 wind now -0.12",
                "T3 W2 took 10 Burn (Burning status)",
                "T3 W2 to act",
            ]
        );
    }

    #[test]
    fn lightning_arc_names_artificer_on_hit_and_avoids_air_on_miss() {
        let t = tables();
        let mut log = EventLog::new();
        // Arc hitting W2: names W2, not Air.
        log.push(
            &t,
            0,
            &[
                SimEvent::Cast {
                    artificer: ArtificerId(0),
                    slot: 0,
                    aim: 0,
                    power: 100,
                },
                SimEvent::Damage {
                    artificer: ArtificerId(1),
                    amount: 20,
                    kind: DamageKind::Shock,
                    at: Px { x: 366, y: 116 },
                    cause: DamageCause::Arc,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Impact {
                    body: BodyId(1),
                    at: Px { x: 362, y: 116 },
                    mat: MatId::AIR,
                },
            ],
        );
        // Arc hitting top of map / open air: never prints "on Air".
        log.push(
            &t,
            1,
            &[
                SimEvent::Cast {
                    artificer: ArtificerId(0),
                    slot: 0,
                    aim: 16_384,
                    power: 100,
                },
                SimEvent::Impact {
                    body: BodyId(2),
                    at: Px { x: 365, y: 0 },
                    mat: MatId::AIR,
                },
            ],
        );
        log.push(
            &t,
            2,
            &[
                SimEvent::Cast {
                    artificer: ArtificerId(0),
                    slot: 0,
                    aim: 8_192,
                    power: 100,
                },
                SimEvent::Impact {
                    body: BodyId(3),
                    at: Px { x: 250, y: 80 },
                    mat: MatId::AIR,
                },
            ],
        );
        let lines = log.since(0);
        assert!(
            lines.iter().any(|l| l == "T1 impact [362, 116] on W2"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T2 ray left the map at [365, 0] (no hit)"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T3 ray ended at [250, 80] (no hit)"),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|l| l.contains("on Air")),
            "never print 'on Air': {lines:?}"
        );
    }

    /// Q4-7: direct crater gunpowder secondaries on the same tick as a primary impact group into
    /// `N chain explosions` alongside later CA-ignited chain blasts, and attribute secondary blast
    /// damage consistently as `chain reaction blast, by seat N`.
    #[test]
    fn q4_7_crater_secondaries_group_with_ca_chain_blasts_and_attribute_consistently() {
        let t = tables();
        let mut log = EventLog::new();
        let w2 = ArtificerId(1);
        // Tick 1: mortar impacts at [330, 124], detonates r14, and triggers 4 same-tick r6 crater
        // gunpowder secondaries (by seat 1).
        log.push(
            &t,
            1,
            &[
                SimEvent::Impact {
                    body: BodyId(1),
                    at: Px { x: 330, y: 124 },
                    mat: MatId(10),
                },
                SimEvent::Explosion {
                    at: Px { x: 330, y: 123 },
                    radius: 14,
                },
                SimEvent::Damage {
                    artificer: w2,
                    amount: 10,
                    kind: DamageKind::Blast,
                    at: Px { x: 340, y: 124 },
                    cause: DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Explosion {
                    at: Px { x: 330, y: 124 },
                    radius: 6,
                },
                SimEvent::Damage {
                    artificer: w2,
                    amount: 5,
                    kind: DamageKind::Blast,
                    at: Px { x: 340, y: 124 },
                    cause: DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Explosion {
                    at: Px { x: 330, y: 125 },
                    radius: 6,
                },
                SimEvent::Explosion {
                    at: Px { x: 330, y: 126 },
                    radius: 6,
                },
                SimEvent::Explosion {
                    at: Px { x: 331, y: 124 },
                    radius: 6,
                },
            ],
        );
        // Tick 2: 3 CA-ignited r7 chain blasts (by None).
        log.push(
            &t,
            1,
            &[
                SimEvent::Explosion {
                    at: Px { x: 332, y: 126 },
                    radius: 7,
                },
                SimEvent::Damage {
                    artificer: w2,
                    amount: 4,
                    kind: DamageKind::Blast,
                    at: Px { x: 340, y: 124 },
                    cause: DamageCause::Blast,
                    by: None,
                    ticked: false,
                },
                SimEvent::Explosion {
                    at: Px { x: 333, y: 127 },
                    radius: 7,
                },
                SimEvent::Explosion {
                    at: Px { x: 334, y: 128 },
                    radius: 7,
                },
            ],
        );
        let lines = log.since(0);
        // Exactly 1 primary explosion line (r14), NO ungrouped r6 lines.
        let ungrouped_r6: Vec<_> = lines
            .iter()
            .filter(|l| l.contains("explosion r6 at"))
            .collect();
        assert!(
            ungrouped_r6.is_empty(),
            "crater secondaries must not emit ungrouped explosion r6 lines: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l == "T2 explosion r14 at [330, 123]"),
            "primary blast stays its own line: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l
                    .starts_with("T2 7 chain explosions r6-7 between [330, 124] and [334, 128]")),
            "4 crater secondaries + 3 CA blasts must merge into 7 chain explosions: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T2 W2 took 10 Blast (blast, by seat 1)"),
            "primary blast damage: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T2 W2 took 5 Blast (chain reaction blast, by seat 1)"),
            "crater secondary damage labelled as chain reaction blast by seat 1: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "T2 W2 took 4 Blast (chain reaction blast)"),
            "CA chain blast damage: {lines:?}"
        );
    }
}

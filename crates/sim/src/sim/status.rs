//! Artificer statuses (tech §3.3, CD §2.3): which stains are active, damage-taken modifiers,
//! start-of-turn damage, per-kind decay, and the code-keyed behaviours the modifier list cannot
//! express (Wet douses Burning; Oiled + fire is Inferno).
//!
//! A stain gauge (`0..=100`) is the status: the status is **active** while its gauge is at or
//! above the row's `threshold`. A kind with no row in `Tables::statuses` is never active.
//! Gauges decay at the start of their artificer's own turn by `ceil(100 / duration_turns)`, so a
//! full gauge lasts `duration_turns` turns.

use super::actors::Artificer;
use crate::tables::{StatusKind, StatusMod, StatusProps};
use crate::{ArtificerId, DamageCause, DamageKind, STATUS_KINDS, SeatId, SimEvent, Tables};

/// Inferno (CD §2.3): an Oiled artificer touched by fire takes this burst at once.
pub(super) const INFERNO_BURST: u16 = 12;
/// Decay per turn for a kind without a status row.
const DEFAULT_DECAY: u8 = 50;

/// Every status kind, in `StatusKind as usize` order.
pub(super) const KINDS: [StatusKind; STATUS_KINDS] = [
    StatusKind::Wet,
    StatusKind::Oiled,
    StatusKind::Burning,
    StatusKind::Corroding,
    StatusKind::Slimed,
    StatusKind::Choking,
    StatusKind::Chilled,
    StatusKind::Shocked,
    StatusKind::Polymorphed,
];

pub(super) fn row(t: &Tables, kind: StatusKind) -> Option<&StatusProps> {
    t.statuses.iter().find(|s| s.kind == kind)
}

/// `kind` is active on `w`: its gauge has reached the row's threshold.
pub(super) fn active(t: &Tables, w: &Artificer, kind: StatusKind) -> bool {
    row(t, kind).is_some_and(|r| w.stains[kind as usize] >= r.threshold.max(1))
}

/// The damage class a status's start-of-turn damage deals.
fn dot_kind(kind: StatusKind) -> DamageKind {
    match kind {
        StatusKind::Corroding => DamageKind::Corrode,
        StatusKind::Choking => DamageKind::Choke,
        StatusKind::Shocked => DamageKind::Shock,
        _ => DamageKind::Burn,
    }
}

/// `amount` after every active status's `DamageTakenPct` for `kind` (signed deltas, summed;
/// never below 0).
pub(super) fn scaled(t: &Tables, w: &Artificer, amount: u16, kind: DamageKind) -> u16 {
    let mut pct = 100i32;
    for k in KINDS {
        if !active(t, w, k) {
            continue;
        }
        for m in row(t, k).map_or(&[][..], |r| &r.modifiers[..]) {
            if let StatusMod::DamageTakenPct { kind: dk, pct: p } = *m
                && dk == kind
            {
                pct += i32::from(p);
            }
        }
    }
    let v = i32::from(amount) * pct.max(0) / 100;
    u16::try_from(v).unwrap_or(u16::MAX)
}

/// Deals `amount` of `kind` to `w`, scaled by its statuses, and reports it with its `cause` and
/// the responsible seat `by` (`None` = environment).
pub(super) fn hurt(
    t: &Tables,
    w: &mut Artificer,
    amount: u16,
    kind: DamageKind,
    cause: DamageCause,
    by: Option<SeatId>,
    out: &mut Vec<SimEvent>,
) {
    if amount == 0 || !w.alive {
        return;
    }
    deal(w, scaled(t, w, amount, kind), kind, cause, by, out);
}

/// Deals `amount` (already scaled by statuses) of `kind` to `w` and reports it.
pub(super) fn deal(
    w: &mut Artificer,
    amount: u16,
    kind: DamageKind,
    cause: DamageCause,
    by: Option<SeatId>,
    out: &mut Vec<SimEvent>,
) {
    if amount == 0 || !w.alive {
        return;
    }
    w.hp = w.hp.saturating_sub(amount);
    out.push(SimEvent::Damage {
        artificer: ArtificerId(w.id),
        amount,
        kind,
        at: w.centre(),
        cause,
        by,
    });
}

/// Fire reached `w` (a flame cell, a spark bolt hit): an active Oiled coat flashes into an
/// Inferno (CD §2.3): `INFERNO_BURST` burn damage at once (Oiled doubles it), the coat is
/// consumed and the artificer is fully Burning.
///
/// The burst comes once per ignition: a artificer already Burning (standing in burning oil, which
/// re-coats it every few ticks) loses the fresh coat to the flames without another burst.
pub(super) fn ignite(t: &Tables, w: &mut Artificer, out: &mut Vec<SimEvent>) {
    if !active(t, w, StatusKind::Oiled) || active(t, w, StatusKind::Wet) {
        return;
    }
    let before = w.stains;
    if !active(t, w, StatusKind::Burning) {
        hurt(
            t,
            w,
            INFERNO_BURST,
            DamageKind::Burn,
            DamageCause::Inferno,
            None,
            out,
        );
    }
    w.stains[StatusKind::Oiled as usize] = 0;
    w.stains[StatusKind::Burning as usize] = 100;
    report(t, w, &before, out);
}

/// Start of the artificer's own turn (CD §1.3 `TURN_INTRO`): every active status's
/// `StartOfTurnDamage`, then each gauge decays by its kind's rate. In turn-based matches
/// (`limited`) that damage is part of [`crate::LINGER_LIMIT`].
pub(super) fn turn_start(t: &Tables, w: &mut Artificer, limited: bool, out: &mut Vec<SimEvent>) {
    for k in KINDS {
        if !active(t, w, k) {
            continue;
        }
        let dmg: u16 = row(t, k).map_or(0, |r| {
            r.modifiers
                .iter()
                .map(|m| match *m {
                    StatusMod::StartOfTurnDamage(n) => n,
                    _ => 0,
                })
                .fold(0, u16::saturating_add)
        });
        let mut dmg = scaled(t, w, dmg, dot_kind(k));
        if limited {
            dmg = w.linger(dmg);
        }
        let cause = DamageCause::Status { stain: k as u8 }; // < STATUS_KINDS
        deal(w, dmg, dot_kind(k), cause, None, out);
    }
    let before = w.stains;
    for k in KINDS {
        let rate = row(t, k).map_or(DEFAULT_DECAY, |r| {
            let d = u16::from(r.duration_turns.max(1));
            u8::try_from(100u16.div_ceil(d)).unwrap_or(100)
        });
        let g = &mut w.stains[k as usize];
        *g = g.saturating_sub(rate);
    }
    report(t, w, &before, out);
}

/// Adds contact gauge `rates` (one tick of touching cells). Water washes off fire, oil, acid and
/// slime; an active Wet coat keeps Burning from taking hold (CD §2.3). Fire touching a dry
/// artificer burns oil off as it lands, so burning oil does not re-coat (and re-`Inferno`, and
/// re-announce `Oiled`) every few ticks; the coat it already wore went up in [`ignite`].
pub(super) fn stain(
    t: &Tables,
    w: &mut Artificer,
    rates: &[u8; STATUS_KINDS],
    out: &mut Vec<SimEvent>,
) {
    let before = w.stains;
    let wet = rates[StatusKind::Wet as usize] > 0 || active(t, w, StatusKind::Wet);
    let fire = rates[StatusKind::Burning as usize] > 0 && !wet;
    for (k, (g, &r)) in w.stains.iter_mut().zip(rates).enumerate() {
        if (wet && k == StatusKind::Burning as usize) || (fire && k == StatusKind::Oiled as usize) {
            continue;
        }
        *g = g.saturating_add(r).min(100);
    }
    if rates[StatusKind::Wet as usize] > 0 {
        for k in [
            StatusKind::Burning,
            StatusKind::Oiled,
            StatusKind::Corroding,
            StatusKind::Slimed,
        ] {
            w.stains[k as usize] = 0;
        }
    }
    report(t, w, &before, out);
}

/// `StainChanged` when a gauge crosses a quarter mark or empties (not on every tick), and
/// `StatusApplied` when it reaches its status threshold.
pub(super) fn report(
    t: &Tables,
    w: &Artificer,
    before: &[u8; STATUS_KINDS],
    out: &mut Vec<SimEvent>,
) {
    for (k, (&a, &b)) in before.iter().zip(&w.stains).enumerate() {
        if a / 25 != b / 25 || (a > 0 && b == 0) {
            out.push(SimEvent::StainChanged {
                artificer: ArtificerId(w.id),
                stain: k as u8, // < STATUS_KINDS
                gauge: b,
            });
        }
        if let Some(r) = row(t, KINDS[k]) {
            let th = r.threshold.max(1);
            if a < th && b >= th {
                out.push(SimEvent::StatusApplied {
                    artificer: ArtificerId(w.id),
                    status: k as u8, // < STATUS_KINDS
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::StatusProps;

    /// The shipped Phase 1 rows (content/statuses.ron).
    fn tables() -> Tables {
        let mut t = Tables::minimal();
        let row = |kind, threshold, duration_turns, modifiers| StatusProps {
            kind,
            threshold,
            duration_turns,
            modifiers,
        };
        t.statuses = vec![
            row(
                StatusKind::Wet,
                30,
                2,
                vec![
                    StatusMod::DamageTakenPct {
                        kind: DamageKind::Burn,
                        pct: -50,
                    },
                    StatusMod::DamageTakenPct {
                        kind: DamageKind::Shock,
                        pct: 100,
                    },
                ],
            ),
            row(
                StatusKind::Oiled,
                30,
                3,
                vec![StatusMod::DamageTakenPct {
                    kind: DamageKind::Burn,
                    pct: 100,
                }],
            ),
            row(
                StatusKind::Burning,
                40,
                2,
                vec![StatusMod::StartOfTurnDamage(10)],
            ),
            row(
                StatusKind::Corroding,
                25,
                1,
                vec![StatusMod::StartOfTurnDamage(8)],
            ),
        ];
        t
    }

    fn artificer() -> Artificer {
        Artificer::new(0, 0, 0, (100, 100), 120)
    }

    #[test]
    fn burning_ticks_ten_at_turn_start_for_two_turns() {
        let t = tables();
        let mut w = artificer();
        w.stains[StatusKind::Burning as usize] = 100;
        let mut out = Vec::new();
        for _ in 0..3 {
            turn_start(&t, &mut w, true, &mut out);
        }
        assert_eq!(w.hp, 100, "two ticks of 10, then out");
        assert_eq!(w.stains[StatusKind::Burning as usize], 0);
    }

    #[test]
    fn corroding_coat_ticks_once_and_oil_lasts_three_turns() {
        let t = tables();
        let mut w = artificer();
        w.stains[StatusKind::Corroding as usize] = 100;
        w.stains[StatusKind::Oiled as usize] = 100;
        let mut out = Vec::new();
        turn_start(&t, &mut w, true, &mut out);
        assert_eq!(w.hp, 112);
        assert_eq!(w.stains[StatusKind::Corroding as usize], 0);
        assert_eq!(w.stains[StatusKind::Oiled as usize], 66);
        turn_start(&t, &mut w, true, &mut out);
        turn_start(&t, &mut w, true, &mut out);
        assert_eq!(w.stains[StatusKind::Oiled as usize], 0);
        assert_eq!(w.hp, 112);
    }

    #[test]
    fn wet_halves_burns_and_doubles_shocks() {
        let t = tables();
        let mut w = artificer();
        assert_eq!(scaled(&t, &w, 20, DamageKind::Shock), 20);
        w.stains[StatusKind::Wet as usize] = 29;
        assert_eq!(scaled(&t, &w, 20, DamageKind::Shock), 20, "below threshold");
        w.stains[StatusKind::Wet as usize] = 30;
        assert_eq!(scaled(&t, &w, 20, DamageKind::Shock), 40);
        assert_eq!(scaled(&t, &w, 20, DamageKind::Burn), 10);
        assert_eq!(scaled(&t, &w, 20, DamageKind::Blast), 20);
    }

    #[test]
    fn inferno_bursts_once_on_an_oiled_artificer_and_not_on_a_wet_one() {
        let t = tables();
        let mut w = artificer();
        let mut out = Vec::new();
        ignite(&t, &mut w, &mut out);
        assert_eq!(w.hp, 120, "no coat, no inferno");
        w.stains[StatusKind::Oiled as usize] = 50;
        ignite(&t, &mut w, &mut out);
        assert_eq!(w.hp, 120 - 2 * INFERNO_BURST, "Oiled doubles the burst");
        assert_eq!(w.stains[StatusKind::Burning as usize], 100);
        assert_eq!(w.stains[StatusKind::Oiled as usize], 0);
        ignite(&t, &mut w, &mut out);
        assert_eq!(w.hp, 120 - 2 * INFERNO_BURST, "the coat is spent");
        // Wading through patchy burning oil: three ticks of oil re-coat, the fourth touches
        // fire. The artificer is already Burning, so the coat burns off without another burst.
        let mut oil = [0u8; STATUS_KINDS];
        oil[StatusKind::Oiled as usize] = 10;
        let mut both = oil;
        both[StatusKind::Burning as usize] = 25;
        for i in 0..600 {
            if i % 4 == 3 {
                ignite(&t, &mut w, &mut out);
                stain(&t, &mut w, &both, &mut out);
            } else {
                stain(&t, &mut w, &oil, &mut out);
            }
        }
        assert_eq!(w.hp, 120 - 2 * INFERNO_BURST, "no burst while Burning");
        // Once the fire is out and the gauge lapses, a new coat can burst again.
        w.stains[StatusKind::Burning as usize] = 0;
        w.stains[StatusKind::Oiled as usize] = 50;
        ignite(&t, &mut w, &mut out);
        assert_eq!(w.hp, 120 - 4 * INFERNO_BURST, "a fresh ignition bursts");
        assert!(
            out.iter()
                .any(|e| matches!(e, SimEvent::StatusApplied { .. }))
        );

        let mut v = artificer();
        v.stains[StatusKind::Oiled as usize] = 50;
        v.stains[StatusKind::Wet as usize] = 50;
        ignite(&t, &mut v, &mut out);
        assert_eq!(v.hp, 120, "wet wizards do not catch");
    }

    /// Fire and oil touching at once: the oil burns off as it lands, so the Oiled gauge never
    /// climbs and `StatusApplied` is not re-announced every few ticks (E1 finding).
    #[test]
    fn burning_oil_does_not_coat_or_reannounce() {
        let t = tables();
        let mut w = artificer();
        let mut both = [0u8; STATUS_KINDS];
        both[StatusKind::Oiled as usize] = 10;
        both[StatusKind::Burning as usize] = 25;
        let mut out = Vec::new();
        for _ in 0..600 {
            ignite(&t, &mut w, &mut out);
            stain(&t, &mut w, &both, &mut out);
        }
        assert_eq!(w.stains[StatusKind::Oiled as usize], 0);
        assert_eq!(w.stains[StatusKind::Burning as usize], 100);
        let applied: Vec<u8> = out
            .iter()
            .filter_map(|e| match e {
                SimEvent::StatusApplied { status, .. } => Some(*status),
                _ => None,
            })
            .collect();
        assert_eq!(applied, [StatusKind::Burning as u8], "announced once");
        // A wet coat keeps fire off, so oil still lands on a wet artificer.
        let mut v = artificer();
        v.stains[StatusKind::Wet as usize] = 50;
        stain(&t, &mut v, &both, &mut out);
        assert_eq!(v.stains[StatusKind::Oiled as usize], 10);
        assert_eq!(v.stains[StatusKind::Burning as usize], 0);
    }

    #[test]
    fn water_washes_and_a_wet_coat_keeps_fire_off() {
        let t = tables();
        let mut w = artificer();
        w.stains[StatusKind::Oiled as usize] = 80;
        w.stains[StatusKind::Burning as usize] = 80;
        let mut rates = [0u8; STATUS_KINDS];
        rates[StatusKind::Wet as usize] = 10;
        let mut out = Vec::new();
        stain(&t, &mut w, &rates, &mut out);
        assert_eq!(w.stains[StatusKind::Oiled as usize], 0);
        assert_eq!(w.stains[StatusKind::Burning as usize], 0);
        w.stains[StatusKind::Wet as usize] = 50;
        let mut fire = [0u8; STATUS_KINDS];
        fire[StatusKind::Burning as usize] = 25;
        stain(&t, &mut w, &fire, &mut out);
        assert_eq!(
            w.stains[StatusKind::Burning as usize],
            0,
            "wet does not catch fire"
        );
    }
}

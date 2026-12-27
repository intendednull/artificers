//! Artificer statuses (tech §3.3, CD §2.3): which stains are active, damage-taken modifiers,
//! start-of-turn damage, per-kind decay, and the code-keyed behaviours the modifier list cannot
//! express (Wet douses Burning; Oiled + fire is Inferno).
//!
//! A stain gauge (`0..=100`) is the status: the status is **active** while its gauge is at or
//! above the row's `threshold`. A kind with no row in `Tables::statuses` is never active.
//! Gauges decay at the start of their artificer's own turn by `ceil(100 / duration_turns)`, so a
//! full gauge lasts `duration_turns` turns.

use super::actors::{Artificer, Harm, tick_slot};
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

/// A hit of `kind` that belongs to the current [`crate::DAMAGE_TICK`]: it lands at once, but only what it is above
/// the strongest one so far, which is also what its cause is credited with. So the total does not depend on
/// the order of the hits.
pub(super) fn tick(
    t: &Tables,
    w: &mut Artificer,
    amount: u16,
    kind: DamageKind,
    cause: DamageCause,
    by: Option<SeatId>,
    out: &mut Vec<SimEvent>,
) {
    let amount = scaled(t, w, amount, kind);
    let Some(slot) = tick_slot(kind) else {
        deal(w, amount, kind, cause, by, out);
        return;
    };
    if w.alive && amount > w.dealt[slot] {
        let more = amount - w.dealt[slot];
        w.dealt[slot] = amount;
        deal(w, more, kind, cause, by, out);
    }
}

/// One bit per active status.
pub(super) fn active_bits(t: &Tables, w: &Artificer) -> u16 {
    let on = KINDS.into_iter().filter(|&k| active(t, w, k));
    on.fold(0, |bits, k| bits | bit(k))
}

const fn bit(k: StatusKind) -> u16 {
    1 << k as u16 // < STATUS_KINDS
}

/// Ends a status, also for the rest of this turn.
pub(super) fn cure(w: &mut Artificer, k: StatusKind) {
    w.stains[k as usize] = 0;
    w.afflicted &= !bit(k);
}

/// What the statuses in `bits` do in each [`crate::DAMAGE_TICK`].
pub(super) fn harms(t: &Tables, bits: u16) -> impl Iterator<Item = Harm> {
    let on = KINDS.into_iter().filter(move |&k| bits & bit(k) != 0);
    on.flat_map(|k| {
        let mods = row(t, k).map_or(&[][..], |r| &r.modifiers[..]);
        mods.iter().filter_map(move |m| match *m {
            StatusMod::DamagePerTick(hit) => Some(Harm {
                hit,
                kind: dot_kind(k),
                cause: DamageCause::Status { stain: k as u8 }, // < STATUS_KINDS
                by: None,
            }),
            _ => None,
        })
    })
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
        tick(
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

/// Start of the artificer's own turn (CD §1.3 `TURN_INTRO`), and every two seconds in Live: each gauge decays by
/// its kind's rate.
pub(super) fn turn_start(t: &Tables, w: &mut Artificer, out: &mut Vec<SimEvent>) {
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
            cure(w, k);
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
                vec![StatusMod::DamagePerTick(1)],
            ),
            row(
                StatusKind::Corroding,
                25,
                1,
                vec![StatusMod::DamagePerTick(1)],
            ),
        ];
        t
    }

    fn artificer() -> Artificer {
        Artificer::new(0, 0, 0, (100, 100), 120)
    }

    #[test]
    fn gauges_fade_at_turn_start_and_a_cure_ends_the_turn_s_harm() {
        let t = tables();
        let mut w = artificer();
        w.stains[StatusKind::Burning as usize] = 100;
        w.stains[StatusKind::Corroding as usize] = 100;
        let mut out = Vec::new();
        let mut hurts = vec![];
        for _ in 0..3 {
            w.afflicted = active_bits(&t, &w);
            turn_start(&t, &mut w, &mut out);
            hurts.push(harms(&t, w.afflicted).map(|h| h.kind).collect::<Vec<_>>());
        }
        use DamageKind::{Burn, Corrode};
        assert_eq!(hurts, [vec![Burn, Corrode], vec![Burn], vec![]]);
        assert_eq!(w.hp, 120, "a turn's start itself takes nothing");
        w.stains[StatusKind::Burning as usize] = 100;
        w.afflicted = active_bits(&t, &w);
        cure(&mut w, StatusKind::Burning);
        assert_eq!(harms(&t, w.afflicted).count(), 0);
    }

    /// The total of a tick is the strongest hit of each kind, whatever the order; and whoever made a hit
    /// stronger is credited with what it adds.
    #[test]
    fn the_order_of_hits_in_a_tick_never_changes_the_total() {
        use DamageKind::{Blast, Burn, Shock};
        let t = tables();
        let hits = [
            (Burn, 3, 0),
            (Burn, 8, 1),
            (Blast, 30, 2),
            (Shock, 5, 3),
            (Burn, 5, 4),
        ];
        let mut order = [0, 1, 2, 3, 4];
        let mut tried = 0;
        // Every order (Heap's algorithm).
        fn all(k: usize, a: &mut [usize; 5], f: &mut impl FnMut(&[usize; 5])) {
            if k == 1 {
                return f(a);
            }
            for i in 0..k {
                all(k - 1, a, f);
                a.swap(if k % 2 == 0 { i } else { 0 }, k - 1);
            }
        }
        for wet in [false, true] {
            all(5, &mut order, &mut |order| {
                let mut w = artificer();
                w.stains[StatusKind::Wet as usize] = if wet { 100 } else { 0 };
                let mut out = Vec::new();
                for &i in order {
                    let (kind, hit, by) = hits[i];
                    tick(
                        &t,
                        &mut w,
                        hit,
                        kind,
                        DamageCause::Blast,
                        Some(SeatId(by)),
                        &mut out,
                    );
                }
                let want = if wet { 30 + 4 + 10 } else { 30 + 8 + 5 };
                assert_eq!(120 - w.hp, want, "{order:?}");
                let strongest = |e: &&SimEvent| {
                    matches!(
                        e,
                        SimEvent::Damage {
                            kind: Burn,
                            by: Some(SeatId(1)),
                            ..
                        }
                    )
                };
                assert_eq!(out.iter().filter(strongest).count(), 1);
                tried += 1;
            });
        }
        assert_eq!(tried, 240);
    }

    #[test]
    fn impact_is_never_part_of_a_tick() {
        let t = tables();
        let mut w = artificer();
        for _ in 0..3 {
            tick(
                &t,
                &mut w,
                7,
                DamageKind::Impact,
                DamageCause::Hit,
                None,
                &mut Vec::new(),
            );
        }
        assert_eq!((w.hp, w.dealt), (99, [0; 5]));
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
        assert_eq!(w.hp, 120 - 2 * INFERNO_BURST, "but not twice in one tick");
        w.stains[StatusKind::Burning as usize] = 0;
        w.stains[StatusKind::Oiled as usize] = 50;
        w.dealt = [0; 5];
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

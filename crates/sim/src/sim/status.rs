//! Wizard statuses (tech §3.3, CD §2.3): which stains are active, damage-taken modifiers,
//! start-of-turn damage, per-kind decay, and the code-keyed behaviours the modifier list cannot
//! express (Wet douses Burning; Oiled + fire is Inferno).
//!
//! A stain gauge (`0..=100`) is the status: the status is **active** while its gauge is at or
//! above the row's `threshold`. A kind with no row in `Tables::statuses` is never active.
//! Gauges decay at the start of their wizard's own turn by `ceil(100 / duration_turns)`, so a
//! full gauge lasts `duration_turns` turns.

use super::actors::Wizard;
use crate::tables::{StatusKind, StatusMod, StatusProps};
use crate::{DamageKind, STATUS_KINDS, SimEvent, Tables, WizardId};

/// Inferno (CD §2.3): an Oiled wizard touched by fire takes this burst at once.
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
pub(super) fn active(t: &Tables, w: &Wizard, kind: StatusKind) -> bool {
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
pub(super) fn scaled(t: &Tables, w: &Wizard, amount: u16, kind: DamageKind) -> u16 {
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

/// Deals `amount` of `kind` to `w`, scaled by its statuses, and reports it.
pub(super) fn hurt(
    t: &Tables,
    w: &mut Wizard,
    amount: u16,
    kind: DamageKind,
    out: &mut Vec<SimEvent>,
) {
    if amount == 0 || !w.alive {
        return;
    }
    let amount = scaled(t, w, amount, kind);
    if amount == 0 {
        return;
    }
    w.hp = w.hp.saturating_sub(amount);
    out.push(SimEvent::Damage {
        wizard: WizardId(w.id),
        amount,
        kind,
        at: w.centre(),
    });
}

/// Fire reached `w` (a flame cell, a spark bolt hit): an active Oiled coat flashes into an
/// Inferno (CD §2.3): `INFERNO_BURST` burn damage at once (Oiled doubles it), the coat is
/// consumed and the wizard is fully Burning.
pub(super) fn ignite(t: &Tables, w: &mut Wizard, out: &mut Vec<SimEvent>) {
    if !active(t, w, StatusKind::Oiled) || active(t, w, StatusKind::Wet) {
        return;
    }
    let before = w.stains;
    hurt(t, w, INFERNO_BURST, DamageKind::Burn, out);
    w.stains[StatusKind::Oiled as usize] = 0;
    w.stains[StatusKind::Burning as usize] = 100;
    report(t, w, &before, out);
}

/// Start of the wizard's own turn (CD §1.3 `TURN_INTRO`): every active status's
/// `StartOfTurnDamage`, then each gauge decays by its kind's rate.
pub(super) fn turn_start(t: &Tables, w: &mut Wizard, out: &mut Vec<SimEvent>) {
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
        hurt(t, w, dmg, dot_kind(k), out);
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
/// slime; an active Wet coat keeps Burning from taking hold (CD §2.3).
pub(super) fn stain(
    t: &Tables,
    w: &mut Wizard,
    rates: &[u8; STATUS_KINDS],
    out: &mut Vec<SimEvent>,
) {
    let before = w.stains;
    let wet = rates[StatusKind::Wet as usize] > 0 || active(t, w, StatusKind::Wet);
    for (k, (g, &r)) in w.stains.iter_mut().zip(rates).enumerate() {
        if wet && k == StatusKind::Burning as usize {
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
pub(super) fn report(t: &Tables, w: &Wizard, before: &[u8; STATUS_KINDS], out: &mut Vec<SimEvent>) {
    for (k, (&a, &b)) in before.iter().zip(&w.stains).enumerate() {
        if a / 25 != b / 25 || (a > 0 && b == 0) {
            out.push(SimEvent::StainChanged {
                wizard: WizardId(w.id),
                stain: k as u8, // < STATUS_KINDS
                gauge: b,
            });
        }
        if let Some(r) = row(t, KINDS[k]) {
            let th = r.threshold.max(1);
            if a < th && b >= th {
                out.push(SimEvent::StatusApplied {
                    wizard: WizardId(w.id),
                    status: k as u8, // < STATUS_KINDS
                });
            }
        }
    }
}

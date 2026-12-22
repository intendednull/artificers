//! One cooldown curve for every mode (operator ruling, 2026-12-20).
//!
//! A spell's wait comes from its **full shown price**: the workshop price, including the
//! extra-emitter and extra-ray surcharge, minus the Cooldown levels themselves. It uses the same
//! activity mask that prices the spell, so idle runes and idle levels count zero. Cooldown
//! levels are the only purchase that shortens the wait. Live Trial waits the ticks.
//! Turn-based play waits `ticks / 300` turns, rounded half up: one turn is five seconds, the
//! same rule Duration uses.
//!
//! The curve, in ticks at 60 Hz:
//!
//! | Price without Cooldown levels | Ticks |
//! | --- | --- |
//! | 0–4 | 72 (1.2 s, the floor) |
//! | 5–16 | 150 per point above 4 (2.5 s a point) |
//! | 17–40 | 1 800 + 30 per point above 16 (0.5 s a point) |
//! | above 40 | 2 520 + 15 per point above 40 (0.25 s a point), capped at 3 600 (60 s) |
//!
//! Each Cooldown level removes 300 ticks (5 s, exactly one turn), never below the floor. The
//! level that brings the wait down to the floor is useful. Every later level is Idle and costs
//! nothing ([`useful_cooldown_levels`]).
//!
//! A spell that places lava has a higher floor, [`LAVA_FLOOR_TICKS`]. A lava pool burns a
//! 120-health player from full to nothing, whatever the spell that poured it cost.

use crate::ModuleRef;
use crate::spellbook::cooldown_inputs;
use crate::tables::Tables;

/// The shortest wait any spell has (1.2 s).
pub const COOLDOWN_FLOOR_TICKS: u16 = 72;
/// The shortest wait of a spell that places lava (30 s, six turns). Points
/// stay as they are, so no saved book or link can go over budget. Other
/// spells that deal as much in one turn (160 to 180) cost 18 to 22 points
/// and wait six or seven turns.
pub const LAVA_FLOOR_TICKS: u16 = 1_800;
/// The longest wait any spell has (60 s).
pub const COOLDOWN_CAP_TICKS: u16 = 3_600;
/// What one Cooldown level removes (5 s).
pub const COOLDOWN_LEVEL_TICKS: u16 = 300;
/// One turn of real time (5 s).
pub const TICKS_PER_TURN: u16 = 300;

/// The wait, in ticks, before Cooldown levels, for a spell whose price without them is `price`.
const fn base_ticks(price: u16) -> u32 {
    let p = price as u32;
    let base = if p <= 4 {
        COOLDOWN_FLOOR_TICKS as u32
    } else if p <= 16 {
        150 * (p - 4)
    } else if p <= 40 {
        1_800 + 30 * (p - 16)
    } else {
        2_520 + 15 * (p - 40)
    };
    if base > COOLDOWN_CAP_TICKS as u32 {
        COOLDOWN_CAP_TICKS as u32
    } else {
        base
    }
}

/// The wait after casting a spell priced `price` without its Cooldown levels, with `levels`
/// active Cooldown levels, in ticks.
pub const fn cooldown_ticks_for(price: u16, levels: u8) -> u16 {
    ticks_above(price, levels, COOLDOWN_FLOOR_TICKS)
}

/// The same curve for a spell whose wait never drops below `floor`.
pub(crate) const fn ticks_above(price: u16, levels: u8, floor: u16) -> u16 {
    let cut = COOLDOWN_LEVEL_TICKS as u32 * levels as u32;
    let left = base_ticks(price).saturating_sub(cut);
    if left < floor as u32 {
        floor
    } else {
        left as u16 // ≤ COOLDOWN_CAP_TICKS
    }
}

/// How many Cooldown levels still shorten the wait of a spell priced `price` without them: the
/// level that reaches the floor counts, and every later one is Idle and costs nothing.
pub const fn useful_cooldown_levels(price: u16) -> u8 {
    useful_above(price, COOLDOWN_FLOOR_TICKS)
}

/// [`useful_cooldown_levels`] with a higher floor. It is never more than
/// without one, so a floor can only refund points.
pub(crate) const fn useful_above(price: u16, floor: u16) -> u8 {
    let above = base_ticks(price).saturating_sub(floor as u32);
    above.div_ceil(COOLDOWN_LEVEL_TICKS as u32) as u8 // ≤ 12
}

/// Turn-based wait for a wait of `ticks`: whole turns, rounded half up.
pub const fn cooldown_turns(ticks: u16) -> u8 {
    let turns = (ticks as u32 + TICKS_PER_TURN as u32 / 2) / TICKS_PER_TURN as u32;
    if turns > u8::MAX as u32 {
        u8::MAX
    } else {
        turns as u8
    }
}

/// The wait of a compiled spell, in ticks: its full active price without Cooldown levels, and
/// its active Cooldown levels. A blank shortcut prices at zero and waits the floor.
pub fn spell_cooldown_ticks(t: &Tables, rail: &[ModuleRef]) -> u16 {
    let (price, levels, floor) = cooldown_inputs(t, rail);
    ticks_above(price, levels, floor)
}

/// The wait the same spell would have without its Cooldown levels.
pub fn spell_base_cooldown_ticks(t: &Tables, rail: &[ModuleRef]) -> u16 {
    let (price, _, floor) = cooldown_inputs(t, rail);
    ticks_above(price, 0, floor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_with_price_up_to_the_cap_and_never_saturates_early() {
        let mut last = 0;
        for price in 0..=400 {
            let t = cooldown_ticks_for(price, 0);
            assert!(t >= last, "monotonic at {price}");
            assert!((COOLDOWN_FLOOR_TICKS..=COOLDOWN_CAP_TICKS).contains(&t));
            last = t;
        }
        assert!(cooldown_ticks_for(40, 0) > cooldown_ticks_for(20, 0));
        assert!(cooldown_ticks_for(80, 0) > cooldown_ticks_for(40, 0));
        assert_eq!(cooldown_ticks_for(u16::MAX, 0), COOLDOWN_CAP_TICKS);
    }

    #[test]
    fn approved_table_values() {
        // (price, [L0, L1, L2, L3]) in ticks, as approved by the operator.
        let rows: [(u16, [u16; 4]); 7] = [
            (0, [72, 72, 72, 72]),
            (2, [72, 72, 72, 72]),
            (5, [150, 72, 72, 72]),
            (10, [900, 600, 300, 72]),
            (20, [1_920, 1_620, 1_320, 1_020]),
            (40, [2_520, 2_220, 1_920, 1_620]),
            (80, [3_120, 2_820, 2_520, 2_220]),
        ];
        for (price, ticks) in rows {
            for (levels, want) in ticks.iter().enumerate() {
                assert_eq!(
                    cooldown_ticks_for(price, levels as u8),
                    *want,
                    "{price} L{levels}"
                );
            }
        }
        assert_eq!(
            [3_120, 2_820, 2_520, 2_220].map(cooldown_turns),
            [10, 9, 8, 7],
            "80 points in turns"
        );
        // Geyser (12 points with its extra emitter): 20 s, 4 turns.
        assert_eq!(cooldown_ticks_for(12, 0), 1_200);
        assert_eq!(cooldown_turns(1_200), 4);
    }

    #[test]
    fn every_level_shortens_until_the_floor() {
        for price in 0..=120 {
            let mut prev = cooldown_ticks_for(price, 0);
            for levels in 1..=20 {
                let t = cooldown_ticks_for(price, levels);
                assert!(t == COOLDOWN_FLOOR_TICKS || prev - t == COOLDOWN_LEVEL_TICKS);
                assert!(t <= prev);
                prev = t;
            }
        }
        assert_eq!(cooldown_ticks_for(1_000, u8::MAX), COOLDOWN_FLOOR_TICKS);
    }

    #[test]
    fn useful_levels_end_with_the_one_that_reaches_the_floor() {
        for price in 0..=u16::MAX {
            let useful = useful_cooldown_levels(price);
            assert_eq!(
                cooldown_ticks_for(price, useful),
                COOLDOWN_FLOOR_TICKS,
                "{price}"
            );
            if useful > 0 {
                assert!(
                    cooldown_ticks_for(price, useful - 1) > COOLDOWN_FLOOR_TICKS,
                    "{price}: level {useful} still shortens the wait"
                );
            }
        }
        // At or under 4 points nothing is left to shorten.
        assert_eq!(useful_cooldown_levels(4), 0);
        // 150 → 72 in one level; a second would be Idle.
        assert_eq!(useful_cooldown_levels(5), 1);
        // 6 points: 300 → 72 in one level. 7 points: 450 → 150 → 72, so the second level, which
        // only reaches the floor, is still useful.
        assert_eq!(
            (cooldown_ticks_for(6, 0), useful_cooldown_levels(6)),
            (300, 1)
        );
        assert_eq!(
            (cooldown_ticks_for(7, 0), useful_cooldown_levels(7)),
            (450, 2)
        );
        assert_eq!(useful_cooldown_levels(u16::MAX), 12);
    }

    #[test]
    fn turns_round_half_up() {
        assert_eq!(cooldown_turns(72), 0);
        assert_eq!(cooldown_turns(149), 0);
        assert_eq!(cooldown_turns(150), 1);
        assert_eq!(cooldown_turns(449), 1);
        assert_eq!(cooldown_turns(450), 2);
        assert_eq!(cooldown_turns(COOLDOWN_CAP_TICKS), 12);
        assert_eq!(cooldown_turns(u16::MAX), 218);
    }
}

//! Integer trigonometry and square roots (tech §2.2 rule 1).
//!
//! `sin`/`cos` read a quarter-wave table in Q14 (16 384 = 1.0) with 1024 steps per quarter
//! turn, built at compile time by integer-only Taylor series, so every target gets the same bits.
//!
//! Public so that code predicting sim behaviour (the agent's aim preview, tech §5.3) uses the
//! exact same bits as the sim.

use crate::Angle;

/// 1.0 in the table's fixed point.
pub const Q14: i32 = 1 << 14;

/// Steps per quarter turn.
const STEPS: usize = 1024;

/// `SIN[i] = round(sin(i / 1024 · π/2) · 16 384)` for `i` in `0..=1024`.
const SIN: [i32; STEPS + 1] = build_table();

const fn build_table() -> [i32; STEPS + 1] {
    // Q30 arithmetic in i64: π/2 · 2^30.
    const HALF_PI_Q30: i64 = 1_686_629_713;
    const ONE_Q30: i64 = 1 << 30;
    let mut t = [0i32; STEPS + 1];
    let mut i = 0;
    while i <= STEPS {
        let x = HALF_PI_Q30 * i as i64 / STEPS as i64;
        let mut term = x;
        let mut sum = x;
        let mut k = 1i64;
        while k <= 7 {
            term = -(term * x / ONE_Q30) * x / ONE_Q30 / ((2 * k) * (2 * k + 1));
            sum += term;
            k += 1;
        }
        // Q30 → Q14 with rounding.
        t[i] = ((sum + (1 << 15)) >> 16) as i32;
        i += 1;
    }
    t
}

/// Sine of a binary angle in Q14 (0 = right, 16 384 = up).
pub fn sin(a: Angle) -> i32 {
    let quadrant = a >> 14;
    let idx = usize::from((a & 0x3FFF) >> 4);
    match quadrant {
        0 => SIN[idx],
        1 => SIN[STEPS - idx],
        2 => -SIN[idx],
        _ => -SIN[STEPS - idx],
    }
}

/// Cosine of a binary angle in Q14.
pub fn cos(a: Angle) -> i32 {
    sin(a.wrapping_add(0x4000))
}

/// `floor(sqrt(n))`.
pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_endpoints_and_golden_values() {
        assert_eq!(sin(0), 0);
        assert_eq!(sin(0x4000), Q14);
        assert_eq!(sin(0x8000), 0);
        assert_eq!(sin(0xC000), -Q14);
        assert_eq!(cos(0), Q14);
        // 30° and 45°: 16 384 · 0.5 and 16 384 · 0.7071.
        assert_eq!(sin(0x1555), 8185); // 30° rounds down to index 341 of 1024
        assert_eq!(sin(0x2000), 11585);
        // Golden: a change here is a behaviour change on every target (INV-2).
        let sum: i64 = (0..=u16::MAX)
            .step_by(97)
            .map(|a| i64::from(sin(a)) * i64::from(a))
            .sum();
        assert_eq!(sum, GOLDEN_SUM);
    }

    const GOLDEN_SUM: i64 = -115_459_216_206;

    #[test]
    fn isqrt_is_exact() {
        for n in [0u64, 1, 2, 3, 4, 15, 16, 17, 99, 100, 1 << 40, u64::MAX] {
            let r = isqrt(n);
            assert!(r * r <= n);
            assert!((r + 1).checked_mul(r + 1).is_none_or(|s| s > n));
        }
    }
}

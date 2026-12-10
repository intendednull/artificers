//! Stateless, counter-based randomness (tech §2.2 rule 3).
//!
//! There is no RNG state to advance, so results never depend on evaluation order.

/// A 32-bit pseudo-random value for `(seed, tick, x, y, stream)`.
///
/// `stream` separates independent uses at the same cell and tick (movement, reaction sampling,
/// shade …). Track A may tune the mixer; changing it is a behaviour change (`SIM_VERSION`).
pub fn rng(seed: u64, tick: u32, x: u16, y: u16, stream: u8) -> u32 {
    let key = u64::from(tick) | (u64::from(x) << 32) | (u64::from(y) << 48);
    let h = mix64(seed ^ mix64(key ^ (u64::from(stream).wrapping_mul(0xD6E8_FEB8_6659_FD93))));
    (h >> 32) as u32
}

/// SplitMix64 finaliser.
pub(crate) const fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::rng;

    #[test]
    fn is_a_pure_function_of_its_inputs() {
        assert_eq!(rng(7, 3, 10, 20, 0), rng(7, 3, 10, 20, 0));
        // Each coordinate matters.
        let base = rng(7, 3, 10, 20, 0);
        for other in [
            rng(8, 3, 10, 20, 0),
            rng(7, 4, 10, 20, 0),
            rng(7, 3, 11, 20, 0),
            rng(7, 3, 10, 21, 0),
            rng(7, 3, 10, 20, 1),
        ] {
            assert_ne!(base, other);
        }
    }

    /// Golden values: a change here is a behaviour change across every target (INV-2).
    #[test]
    fn golden_values() {
        assert_eq!(rng(0, 0, 0, 0, 0), GOLDEN[0]);
        assert_eq!(rng(0xDEAD_BEEF, 1234, 511, 287, 3), GOLDEN[1]);
    }

    const GOLDEN: [u32; 2] = [2_802_244_911, 2_139_482_915];
}

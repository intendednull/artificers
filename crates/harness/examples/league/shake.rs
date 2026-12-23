//! Simulated aim error (`--aim-error=DEGREES,POWER`), so a frozen script misses like a person.
use sim::{Act, TickInput};

/// Standard deviations: tenths of a degree, and points of power.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shake {
    pub aim: u32,
    pub power: u32,
}

/// SplitMix64.
fn next(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A bell curve in thousandths of its standard deviation: twelve even draws less their mean.
fn bell(x: &mut u64) -> i64 {
    (0..12).map(|_| (next(x) % 1001) as i64).sum::<i64>() - 6000
}

impl Shake {
    pub fn parse(v: &str) -> Option<Shake> {
        let (aim, power) = v.split_once(',')?;
        Some(Shake {
            aim: aim.parse::<u32>().ok().filter(|n| *n <= 90)? * 10,
            power: power.parse().ok().filter(|n| *n <= 100)?,
        })
    }

    /// It depends only on the match seed and `key` (the turn), so both seat orders of a pairing
    /// get the same luck, and a replay repeats it.
    pub fn apply(self, seed: u64, key: u64, mut input: TickInput) -> TickInput {
        if self.aim == 0 && self.power == 0 {
            return input;
        }
        if let Some(Act::Cast { slot, power }) = input.act {
            let mut x = seed.wrapping_mul(1_000_003) ^ key.wrapping_mul(0x5851_F42D_4C95_7F2D);
            let off = |x: &mut u64, sd: u32| (bell(x) * i64::from(sd) / 1000) as i32;
            let aim = agent::decideg_from_angle(input.aim) + off(&mut x, self.aim);
            input.aim = agent::angle_from_decideg(aim);
            let power = (i32::from(power) + off(&mut x, self.power)).clamp(1, 100) as u8;
            input.act = Some(Act::Cast { slot, power });
        }
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_is_centred_and_has_the_asked_spread() {
        let mut x = 7;
        let n = 20_000;
        let draws: Vec<_> = (0..n).map(|_| bell(&mut x)).collect();
        let mean = draws.iter().sum::<i64>() / n;
        let var = draws.iter().map(|d| (d - mean).pow(2)).sum::<i64>() / n;
        assert!(mean.abs() < 30, "{mean}");
        assert!((960_000..1_040_000).contains(&var), "{var}");
    }
}

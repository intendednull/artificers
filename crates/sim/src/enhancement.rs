//! Shared mechanical units for the compiler, prices, restores and workshop.
//! These are derived from the world's extent, the recipe representation and
//! the integer clocks. They deliberately do not depend on BOOK_MAX_PTS.

use crate::sim::{MAX_H, MAX_W};
use crate::{FX_ONE, Fx, GAS_H, GAS_W, LIVE_FIELD_TICKS_PER_TURN, SPELL_MAX_MODULES};

/// Longest segment with both endpoints inside the largest arena, rounded up.
pub const WORLD_SPAN: u16 = ((MAX_W as u32).pow(2) + (MAX_H as u32).pow(2)).isqrt() as u16 + 1;
/// No single emission can buy more than all the other positions on its rail.
pub const LEVELS: u16 = (SPELL_MAX_MODULES - 1) as u16;
pub const STEP: u16 = 20;
pub const MAX_PERCENT: u16 = 100 + LEVELS * STEP;
pub const PULSE_START: u16 = 3;
pub const PULSE_LIMIT: u16 = PULSE_START + LEVELS;
pub const PULSE_SPACING: u32 = 40 * 16; // sixteenths of a pixel
/// The largest base (a tripwire) lasts two units. Leave room for a
/// two-unit timer in the same u16 clock, even in a real-time session.
pub const MAX_DURATION: u16 = 2 + LEVELS;
pub const MAX_DURATION_PERCENT: u16 = (1 + LEVELS) * 100;
pub const BALL_SPEED: Fx = WORLD_SPAN as Fx * FX_ONE;
/// Maximum nozzle span along either axis. The dominant DDA component
/// advances exactly one cell per cross-section or offset.
pub const GAS_SIDE: u16 = if GAS_W > GAS_H { GAS_W } else { GAS_H };
pub const GAS_RADIUS: u16 = ((GAS_W as u32).pow(2) + (GAS_H as u32).pow(2)).isqrt() as u16 + 1;
pub const STROKE_RADIUS: u16 = u8::MAX as u16; // stored with each pen and tripwire
pub const WIDTH: u16 = 2 * WORLD_SPAN;
pub const SENSOR_BASE: u16 = 22;
pub const TRANSFORM_BASE: u16 = 18;

const _: () = {
    assert!(PULSE_LIMIT <= u8::MAX as u16);
    assert!(MAX_DURATION <= u16::MAX / LIVE_FIELD_TICKS_PER_TURN);
    assert!(MAX_PERCENT <= u16::MAX / 3);
};

pub const fn scale(base: u16, percent: u16) -> u16 {
    let product = base as u32 * percent as u32 / 100;
    if product > u16::MAX as u32 {
        u16::MAX
    } else {
        product as u16
    }
}

pub const fn stamp_side(percent: u16) -> u16 {
    scale(32, percent)
}

pub const fn element_volume(percent: u16) -> u16 {
    scale(64, percent)
}

/// Preserve fractions until the contact test. One level adds 0.6 px.
pub const fn ball_radius_hundredths(percent: u16) -> u16 {
    percent.saturating_mul(3)
}

pub fn pulse_count(levels: u16) -> u8 {
    PULSE_START.saturating_add(levels).min(PULSE_LIMIT) as u8
}

pub fn duration_turns(base: u16, levels: u16) -> u16 {
    base.saturating_add(levels).min(MAX_DURATION)
}

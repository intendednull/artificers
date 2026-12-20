//! Fuse clocks start at cast. One Duration level adds five seconds to
//! the fuse and one turn to any field on the same emitter.
use super::*;

pub(super) fn is_fuse(key: &str) -> bool {
    matches!(key, "short_fuse" | "timed_fuse")
}

pub(super) fn delay(t: &sim::Tables, rail: &[ModuleRef], owner: usize) -> Option<String> {
    let ticks = u32::from(sim::fuse_ticks(t, rail, owner)?);
    let tenths = ticks * 10 / sim::TICKS_PER_SECOND;
    Some(format!("{}.{}s", tenths / 10, tenths % 10))
}

pub(super) fn field(t: &sim::Tables, rail: &[ModuleRef], owner: usize) -> bool {
    let targets = sim::rune_targets(t, rail);
    rail.iter().zip(targets).any(|(r, i)| {
        i == Some(owner as u8)
            && matches!(
                rail::id(t, r),
                "gas" | "black_hole" | "repulsion" | "volcano"
            )
    })
}

//! Split is a modifier with two independent controls. A shape choice
//! rewrites levels on one emitter. Opening and rebound splits stay separate.
use super::*;

pub(super) fn is_level(key: &str) -> bool {
    matches!(key, "split" | "split_ring")
}

pub(super) fn shape(ring: bool) -> &'static str {
    if ring { "Ring" } else { "Fan" }
}

pub(super) fn shape_id(ring: bool) -> &'static str {
    if ring { "split_ring" } else { "split" }
}

pub(super) fn effective_id<'a>(t: &'a sim::Tables, rail: &[ModuleRef], raw: usize) -> &'a str {
    let key = rail::id(t, &rail[raw]);
    if is_level(key)
        && let Some((_, ring, _)) = sim::split_info(t, rail, raw)
    {
        return shape_id(ring);
    }
    key
}

pub(super) fn value(t: &sim::Tables, rail: &[ModuleRef], raw: usize) -> Option<String> {
    let (rays, ring, _) = sim::split_info(t, rail, raw)?;
    Some(format!("{} · {rays} rays", shape(ring)))
}

/// An imported or dragged recipe can have separated levels. Keep them in
/// place so that changing shape never reorders a different modifier.
pub(super) fn set_shape(t: &sim::Tables, rail: &mut [ModuleRef], raw: usize, module: u8) {
    let targets = sim::rune_targets(t, rail);
    let Some(owner) = targets[raw] else {
        rail[raw].module = module;
        return;
    };
    // A terminal split is the only case where two independent shape
    // choices share a target. Use the joint as the boundary between them.
    let joint = rail.iter().enumerate().find_map(|(i, r)| {
        (targets[i] == Some(owner) && rail::id(t, r) == "on_bounce").then_some(i)
    });
    for (i, r) in rail.iter_mut().enumerate() {
        let same_side = joint.is_none_or(|j| (raw > j) == (i > j));
        if targets[i] == Some(owner) && same_side && is_level(rail::id(t, r)) {
            r.module = module;
        }
    }
}

/// Additional levels must carry the effective shape, even when the user
/// selects an earlier level of a mixed-shape imported recipe.
pub(super) fn next_level(t: &sim::Tables, rail: &[ModuleRef], raw: usize) -> ModuleRef {
    let mut next = rail[raw];
    if let Some((_, ring, _)) = sim::split_info(t, rail, raw)
        && let Some(i) = t.modules.iter().position(|m| m.id == shape_id(ring))
    {
        next.module = i as u8;
    }
    next
}

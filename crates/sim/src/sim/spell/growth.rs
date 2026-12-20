//! Stop charging once all the mechanics scaled by an enhancement have
//! reached their limits. A mine's sensor, a bore and a Pulse budget can
//! still grow after the Ball itself reaches maximum speed.
use super::*;

pub(super) const REACH_CAP: u16 = 1024;
pub(super) const JET_WIDTH_CAP: u16 = 16;
pub(super) const PLUME_WIDTH_CAP: u16 = 160;
pub(super) const MINE_REACH: u16 = 22;
pub(super) const MINE_REACH_CAP: u16 = 160;
pub(super) const PULSE_LIMIT: u16 = 8;
pub(super) const TRANSFORM_RADIUS: u16 = 18;

pub(super) fn workshop_blast(t: &Tables) -> Option<u8> {
    t.modules
        .iter()
        .find(|m| m.id == "lobbed_bomb")?
        .stats
        .blast
}

pub(super) fn ball_radius_hundredths(pct: u16) -> u16 {
    pct.min(300) * 3
}

pub(super) fn element_volume(pct: u16) -> u16 {
    (64 * u32::from(pct) / 100).min(640) as u16
}

pub(super) fn stamp_side(pct: u16) -> u16 {
    (32 * u32::from(pct) / 100).min(128) as u16
}

pub(crate) fn enhancement_grows(
    t: &Tables,
    carrier: ModuleRef,
    key: &str,
    prior: u16,
    has: impl Fn(&str) -> bool,
) -> bool {
    let Some(m) = t.modules.get(usize::from(carrier.module)) else {
        return false;
    };
    let id = m.id.as_str();
    let s = m.stats;
    let pct = 100 + 20 * prior;
    let below = |base: u16, cap: u16| u32::from(base) * u32::from(pct) / 100 < u32::from(cap);
    match key {
        "range_up" if id == "ball" => {
            if has("pulse") && 3 + prior < PULSE_LIMIT
                || (has("proximity") || has("when_near")) && below(MINE_REACH, MINE_REACH_CAP)
            {
                return true;
            }
            if has("dig") && !has("sticky") {
                below(s.range, BURROW_DIST_CAP)
            } else {
                i64::from(s.speed) * i64::from(pct) / 100 < i64::from(MAX_SPEED)
            }
        }
        "range_up" => below(s.range, REACH_CAP),
        "size_up" => {
            let grows = match id {
                "ball" => ball_radius_hundredths(pct) != ball_radius_hundredths(pct + 20)
                    || has("dig") && !has("sticky") && below(s.width, BURROW_WIDTH_CAP)
                    || (has("transmute") || has("shatter")) && below(TRANSFORM_RADIUS, TRANSMUTE_RADIUS_CAP)
                    || has("element") && element_volume(pct) != element_volume(pct + 20),
                "brush" => below(s.width, STROKE_MAX_RADIUS),
                "line" => below(s.width, DRILL_WIDTH_CAP),
                "liquid" => below(s.width, JET_WIDTH_CAP),
                "gas" => below(s.width, PLUME_WIDTH_CAP),
                _ => true,
            };
            grows
                || matches!(id, "ball" | "line") && has("create_terrain") && stamp_side(pct) != stamp_side(pct + 20)
                || has("explosive") && workshop_blast(t)
                    .and_then(|i| t.blasts.get(usize::from(i)))
                    .is_some_and(|b| scaled_blast_radius(b, pct) != scaled_blast_radius(b, pct + 20))
        }
        // Only called for a well with no direct hit or blast.
        "force_up" => t.modules.iter()
            .filter(|m| matches!(m.id.as_str(), "black_hole" | "repulsion" | "vortex_core") && has(&m.id))
            .flat_map(|m| &m.behaviours)
            .any(|b| matches!(b, Behaviour::Vortex { strength, .. } if below(*strength, VORTEX_MAX_STRENGTH))),
        _ => true,
    }
}

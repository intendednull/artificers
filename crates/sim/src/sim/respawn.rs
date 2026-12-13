//! Pick-anywhere placement validator, snap, candidate scan, and deterministic fallback
//! (`lives-spec.md` §3, `hub-spec.md` §5.3–§5.4).
//!
//! All coordinates `(x, y)` are Artificer feet positions in grid cells. Integer-only, bounded,
//! pure, never panics.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::actors::Artificer;
use crate::trig::isqrt;
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, CellFlags, Phase};

const W: i32 = ARTIFICER_W as i32;
const H: i32 = ARTIFICER_H as i32;

/// Minimum distance tiers from standing enemies, relaxed only when no candidate passes
/// (`lives-spec.md` §3).
const GAP_TIERS: [i32; 3] = [40, 20, 8];
/// Snap search radius in pixels (`lives-spec.md` §3).
const SNAP_RADIUS: i32 = 16;
/// Column stride for `respawn_spots` (`lives-spec.md` §3).
const SCAN_STRIDE: u16 = 16;
/// Maximum solid-footing distance below feet for candidate spots (`lives-spec.md` §3).
const FOOTING_DEPTH: i32 = 40;
/// Maximum candidates returned by `respawn_spots` (`lives-spec.md` §3).
const MAX_SPOTS: usize = 16;
/// Maximum Bresenham ray steps for sightline test (`lives-spec.md` §5).
const SIGHTLINE_MAX_STEPS: i32 = 300;

/// One validated respawn candidate returned by [`Sim::respawn_spots`] (`lives-spec.md` §1, §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespawnSpot {
    pub x: u16,
    pub y: u16,
    pub enemy_dist: u16,
    pub sightline: bool,
}

impl Sim {
    /// Placement rule (`lives-spec.md` §3): whether feet position `(x, y)` is valid for
    /// `artificer` under the state's active enemy-gap tier (`40 → 20 → 8`).
    pub fn respawn_ok(&self, artificer: ArtificerId, x: u16, y: u16) -> bool {
        let Some(wi) = self.artificer_index(artificer.0) else {
            return false;
        };
        let team = self.state.artificers[wi].team;
        let gap = self.active_gap_tier(team, Some(artificer.0));
        self.respawn_point_ok(team, Some(artificer.0), x, y, gap)
    }

    /// Nearest valid feet position within 16 px of `(x, y)`, if any (`lives-spec.md` §3).
    /// Ties break by smaller `y`, then smaller `x`.
    pub fn respawn_snap(&self, artificer: ArtificerId, x: u16, y: u16) -> Option<(u16, u16)> {
        let wi = self.artificer_index(artificer.0)?;
        let team = self.state.artificers[wi].team;
        self.respawn_snap_for(team, Some(artificer.0), x, y)
    }

    /// Up to 16 candidate spots, ordered farthest from the nearest enemy then by `x`
    /// (`lives-spec.md` §3). `out` is cleared and reused.
    pub fn respawn_spots(&self, artificer: ArtificerId, out: &mut Vec<RespawnSpot>) {
        out.clear();
        let Some(wi) = self.artificer_index(artificer.0) else {
            return;
        };
        let team = self.state.artificers[wi].team;
        self.respawn_spots_for(team, Some(artificer.0), out);
    }

    /// Deterministic fallback feet position for `artificer` (`lives-spec.md` §3). Guaranteed never
    /// to fail, even on an all-lava grid.
    pub fn respawn_fallback(&self, artificer: ArtificerId) -> (u16, u16) {
        let team = self
            .artificer_index(artificer.0)
            .map_or(u8::MAX, |wi| self.state.artificers[wi].team);
        self.respawn_fallback_for(team, Some(artificer.0))
    }

    // ---------------------------------------------------------------- internals

    pub(super) fn respawn_snap_for(
        &self,
        team: u8,
        ignore_id: Option<u8>,
        x: u16,
        y: u16,
    ) -> Option<(u16, u16)> {
        let gap = self.active_gap_tier(team, ignore_id);
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let (ix, iy) = (i32::from(x), i32::from(y));
        let r2 = SNAP_RADIUS * SNAP_RADIUS;
        let mut best: Option<(i32, u16, u16)> = None;
        for dy in -SNAP_RADIUS..=SNAP_RADIUS {
            let cy = iy + dy;
            if cy < 0 || cy >= gh {
                continue;
            }
            for dx in -SNAP_RADIUS..=SNAP_RADIUS {
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let cx = ix + dx;
                if cx < 0 || cx >= gw {
                    continue;
                }
                let (ux, uy) = (cx as u16, cy as u16);
                if self.respawn_point_ok(team, ignore_id, ux, uy, gap) {
                    let cand = (d2, uy, ux);
                    if best.is_none_or(|b| cand < b) {
                        best = Some(cand);
                    }
                }
            }
        }
        best.map(|(_, by, bx)| (bx, by))
    }

    pub(super) fn respawn_spots_for(
        &self,
        team: u8,
        ignore_id: Option<u8>,
        out: &mut Vec<RespawnSpot>,
    ) {
        out.clear();
        for gap in GAP_TIERS {
            self.scan_spots_at_gap(team, ignore_id, gap, out);
            if !out.is_empty() {
                return;
            }
        }
    }

    pub(super) fn respawn_fallback_for(&self, team: u8, ignore_id: Option<u8>) -> (u16, u16) {
        let mut spots = Vec::new();
        self.respawn_spots_for(team, ignore_id, &mut spots);
        if let Some(first) = spots.first() {
            return (first.x, first.y);
        }
        // No footed spot at any gap tier: try topmost safe mid-air point (Rules 1 + 2 + no overlap).
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let mut best: Option<(u16, u16, u16)> = None; // (enemy_dist, x, y)
        let mut x = x_lo;
        while x < x_hi {
            for y in y_lo..y_hi {
                if self.respawn_point_ok(team, ignore_id, x, y, 0) {
                    let ed = self.nearest_enemy_dist(team, ignore_id, x, y);
                    let better = match best {
                        None => true,
                        Some((bd, bx, _)) => ed > bd || (ed == bd && x < bx),
                    };
                    if better {
                        best = Some((ed, x, y));
                    }
                    break;
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        if let Some((_, bx, by)) = best {
            return (bx, by);
        }
        // Final guaranteed fallback: top centre of the map (`lives-spec.md` §3).
        (self.state.w / 2, 16u16.min(self.state.h.saturating_sub(1)))
    }

    fn respawn_bounds(&self) -> (u16, u16, u16, u16) {
        let (w, h) = (self.state.w, self.state.h);
        let x_lo = 12u16.min(w / 4);
        let x_hi = w.saturating_sub(x_lo);
        let y_lo = 16u16.min(h / 4);
        let tide_y_hi = if self.state.turn.tide > 0 {
            h.saturating_sub(self.state.turn.tide)
                .saturating_sub(24)
                .saturating_add(1)
        } else {
            h
        };
        let y_hi = h.saturating_sub(20u16.min(h / 4)).min(tide_y_hi);
        (x_lo, x_hi, y_lo, y_hi)
    }

    fn active_gap_tier(&self, team: u8, ignore_id: Option<u8>) -> i32 {
        for gap in GAP_TIERS {
            if self.has_any_spot_at_gap(team, ignore_id, gap) {
                return gap;
            }
        }
        GAP_TIERS[GAP_TIERS.len() - 1]
    }

    fn has_any_spot_at_gap(&self, team: u8, ignore_id: Option<u8>, gap: i32) -> bool {
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let mut x = x_lo;
        while x < x_hi {
            for y in y_lo..y_hi {
                if self.respawn_point_ok(team, ignore_id, x, y, gap) && self.has_footing(x, y) {
                    return true;
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        false
    }

    fn scan_spots_at_gap(
        &self,
        team: u8,
        ignore_id: Option<u8>,
        gap: i32,
        out: &mut Vec<RespawnSpot>,
    ) {
        out.clear();
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let mut x = x_lo;
        while x < x_hi {
            for y in y_lo..y_hi {
                if self.respawn_point_ok(team, ignore_id, x, y, gap) && self.has_footing(x, y) {
                    let enemy_dist = self.nearest_enemy_dist(team, ignore_id, x, y);
                    let sightline = self.has_enemy_sightline(team, ignore_id, x, y);
                    out.push(RespawnSpot {
                        x,
                        y,
                        enemy_dist,
                        sightline,
                    });
                    break;
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        out.sort_by(|a, b| b.enemy_dist.cmp(&a.enemy_dist).then_with(|| a.x.cmp(&b.x)));
        out.truncate(MAX_SPOTS);
    }

    fn cell_is_hazard(&self, x: i32, y: i32) -> bool {
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        if x < 0 || y < 0 || x >= gw || y >= gh {
            return false;
        }
        let c = self.state.cells[self.idx(x as u16, y as u16)];
        if c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED) {
            return true;
        }
        self.tables
            .mat(c.mat)
            .is_some_and(|p| p.contact_damage.is_some())
    }

    fn respawn_point_ok(&self, team: u8, ignore_id: Option<u8>, x: u16, y: u16, gap: i32) -> bool {
        // Rule 1: bounds and tide clearance.
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        if x < x_lo || x >= x_hi || y < y_lo || y >= y_hi {
            return false;
        }
        let px = i32::from(x) - W / 2;
        let py = i32::from(y) - (H - 1);
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        if px - 2 < 0 || px + W + 2 > gw || py - 2 < 0 || py + H + 2 > gh {
            return false;
        }

        // Rule 2: 12×18 box holds no Solid and no contact-damage hazard; 8×14 hitbox is free.
        for cy in (py - 2)..(py + H + 2) {
            for cx in (px - 2)..(px + W + 2) {
                let c = self.state.cells[self.idx(cx as u16, cy as u16)];
                if self.info(c.mat).phase == Phase::Solid {
                    return false;
                }
                if c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
                    || self
                        .tables
                        .mat(c.mat)
                        .is_some_and(|p| p.contact_damage.is_some())
                {
                    return false;
                }
            }
        }
        if !self.free(px, py) {
            return false;
        }

        // Rule 3: no hitbox overlap with any standing Artificer, and >= gap from standing enemies.
        let cx = px + W / 2;
        let cy = py + H / 2;
        let gap2 = i64::from(gap) * i64::from(gap);
        for other in &self.state.artificers {
            if !other.standing() || ignore_id == Some(other.id) {
                continue;
            }
            let (ox, oy) = other.px();
            if px < ox + W && px + W > ox && py < oy + H && py + H > oy {
                return false;
            }
            if is_enemy(team, other) {
                let oc = other.centre();
                let dx = i64::from(cx - oc.x);
                let dy = i64::from(cy - oc.y);
                if dx * dx + dy * dy < gap2 {
                    return false;
                }
            }
        }
        true
    }

    fn has_footing(&self, x: u16, y: u16) -> bool {
        let gh = i32::from(self.state.h);
        let ix = i32::from(x);
        let iy = i32::from(y);
        for dy in 1..=FOOTING_DEPTH {
            let cy = iy + dy;
            if cy >= gh {
                return false;
            }
            if self.cell_is_hazard(ix, cy) {
                return false;
            }
            if self.blocks(ix, cy) {
                return true;
            }
        }
        false
    }

    fn nearest_enemy_dist(&self, team: u8, ignore_id: Option<u8>, x: u16, y: u16) -> u16 {
        let cx = i32::from(x);
        let cy = i32::from(y) - (H - 1) + H / 2;
        let mut min_d2: Option<u64> = None;
        for other in &self.state.artificers {
            if !other.standing() || ignore_id == Some(other.id) || !is_enemy(team, other) {
                continue;
            }
            let oc = other.centre();
            let dx = i64::from(cx - oc.x);
            let dy = i64::from(cy - oc.y);
            let d2 = (dx * dx + dy * dy) as u64;
            min_d2 = Some(min_d2.map_or(d2, |m| m.min(d2)));
        }
        match min_d2 {
            Some(d2) => u16::try_from(isqrt(d2)).unwrap_or(u16::MAX),
            None => u16::MAX,
        }
    }

    fn has_enemy_sightline(&self, team: u8, ignore_id: Option<u8>, x: u16, y: u16) -> bool {
        let cx = i32::from(x);
        let cy = i32::from(y) - (H - 1) + H / 2;
        for other in &self.state.artificers {
            if !other.standing() || ignore_id == Some(other.id) || !is_enemy(team, other) {
                continue;
            }
            let oc = other.centre();
            if self.clear_ray(cx, cy, oc.x, oc.y) {
                return true;
            }
        }
        false
    }

    fn clear_ray(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        let mut x = x0;
        let mut y = y0;
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx - dy;
        let mut steps = 0;
        while x != x1 || y != y1 {
            if steps >= SIGHTLINE_MAX_STEPS {
                return false;
            }
            steps += 1;
            let e2 = err * 2;
            if e2 > -dy {
                err -= dy;
                x += sx;
            }
            if e2 < dx {
                err += dx;
                y += sy;
            }
            if x == x1 && y == y1 {
                return true;
            }
            if let Some(m) = self.cell_mat(x, y)
                && self.info(m).phase == Phase::Solid
            {
                return false;
            }
        }
        true
    }
}

fn is_enemy(team: u8, other: &Artificer) -> bool {
    other.team != team
}

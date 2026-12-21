//! Pick-anywhere placement validator, snap, candidate scan, and deterministic fallback
//! (`lives-spec.md` §3, `hub-spec.md` §5.3–§5.4).
//!
//! All coordinates `(x, y)` are Artificer feet positions in grid cells. Integer-only, bounded,
//! pure, never panics. Column sweeps maintain a running clear-row height (`12`-wide row test)
//! so candidate and fallback scans touch each column cell at most once across all gap tiers.

use serde::{Deserialize, Serialize};

use super::actors::Artificer;
use super::{MAX_H, Sim};
use crate::trig::isqrt;
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, CellFlags, Phase};

const W: i32 = ARTIFICER_W as i32;
const H: i32 = ARTIFICER_H as i32;
const BOX_H: u16 = ARTIFICER_H + 4; // 18 rows: py-2 .. py+H+2
const HITBOX_POWDER_MASK: u32 = (1u32 << ARTIFICER_H) - 1; // 14 bits for rows y-13..=y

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
        // Fast path: if the requested point itself is valid, d² == 0 is strictly optimal.
        if self.respawn_point_ok(team, ignore_id, x, y, gap) {
            return Some((x, y));
        }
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
                if d2 == 0 || d2 > r2 {
                    continue;
                }
                let cx = ix + dx;
                if cx < 0 || cx >= gw {
                    continue;
                }
                let (ux, uy) = (cx as u16, cy as u16);
                let cand = (d2, uy, ux);
                if best.is_some_and(|b| cand >= b) {
                    continue;
                }
                if self.respawn_point_ok(team, ignore_id, ux, uy, gap) {
                    best = Some(cand);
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
        let (mut tier_spots, _) = self.scan_all_tiers(team, ignore_id, false);
        for spots in &mut tier_spots {
            if !spots.is_empty() {
                spots.sort_by(|a, b| b.enemy_dist.cmp(&a.enemy_dist).then_with(|| a.x.cmp(&b.x)));
                spots.truncate(MAX_SPOTS);
                for s in spots.iter_mut() {
                    s.sightline = self.has_enemy_sightline(team, ignore_id, s.x, s.y);
                }
                out.extend_from_slice(spots);
                return;
            }
        }
    }

    pub(super) fn respawn_fallback_for(&self, team: u8, ignore_id: Option<u8>) -> (u16, u16) {
        let (tier_spots, midair_best) = self.scan_all_tiers(team, ignore_id, true);
        for spots in &tier_spots {
            if let Some(best) = spots
                .iter()
                .min_by(|a, b| b.enemy_dist.cmp(&a.enemy_dist).then_with(|| a.x.cmp(&b.x)))
            {
                return (best.x, best.y);
            }
        }
        if let Some((_, bx, by)) = midair_best {
            return (bx, by);
        }
        // Last resort on a fully obstructed map. Prefer top centre, then
        // the nearest column outside a well core on that same row.
        let (cx, y) = (self.state.w / 2, 16u16.min(self.state.h.saturating_sub(1)));
        let cy = i32::from(y) - (H - 1) + H / 2;
        if self.inside_well_core(i32::from(cx), cy) {
            for step in 1..=cx {
                for x in [cx - step, cx + step] {
                    if x >= ARTIFICER_W / 2
                        && x <= self.state.w.saturating_sub(ARTIFICER_W / 2)
                        && !self.inside_well_core(i32::from(x), cy)
                    {
                        return (x, y);
                    }
                }
            }
        }
        (cx, y)
    }

    fn respawn_bounds(&self) -> (u16, u16, u16, u16) {
        let (w, h) = (self.state.w, self.state.h);
        let x_lo = 12u16.min(w / 4);
        let x_hi = w.saturating_sub(x_lo);
        let y_lo = 16u16.min(h / 4);
        // Once Live Trial is burning everywhere there is no dry high
        // ground to prefer. Keep checking actual hazards, terrain and
        // other actors. A valid pick cannot avoid the ambient pulse.
        let tide_y_hi = if self.state.turn.tide > 0 && !self.full_lava_tide() {
            h.saturating_sub(self.state.turn.tide)
                .saturating_sub(24)
                .saturating_add(1)
        } else {
            h
        };
        let y_hi = h.saturating_sub(20u16.min(h / 4)).min(tide_y_hi);
        (x_lo, x_hi, y_lo, y_hi)
    }

    /// Computes the active enemy-gap tier (`40 → 20 → 8`) in a single column-sweep pass,
    /// returning `40` immediately on the first footed spot found at tier `40`.
    fn active_gap_tier(&self, team: u8, ignore_id: Option<u8>) -> i32 {
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let y_min = y_lo.max((H - 1 + 2) as u16); // py - 2 >= 0 => y >= 15
        let y_max = y_hi.min(self.state.h.saturating_sub(2)); // py + H + 2 <= h => y + 3 <= h
        if y_min >= y_max {
            return GAP_TIERS[GAP_TIERS.len() - 1];
        }
        let mut found_20 = false;
        let mut footing = [false; MAX_H as usize];
        let mut x = x_lo;
        while x < x_hi {
            let px = i32::from(x) - W / 2;
            if px - 2 >= 0 && px + W + 2 <= gw {
                self.fill_column_footing(x, &mut footing);
                let mut clear_run = 0u16;
                let mut powder_mask = 0u32;
                let r_start = y_min - (H - 1 + 2) as u16;
                let r_end = (y_max - 1) + 2;
                for r in r_start..=r_end {
                    if i32::from(r) >= gh {
                        break;
                    }
                    let (clear12, no_powder8) = self.row_12_scan(px, r);
                    powder_mask = (powder_mask << 1) | u32::from(!no_powder8);
                    if clear12 {
                        clear_run = clear_run.saturating_add(1);
                    } else {
                        clear_run = 0;
                    }
                    if r >= y_min + 2 && clear_run >= BOX_H {
                        let y = r - 2;
                        if !footing[usize::from(y)] {
                            continue;
                        }
                        let py = i32::from(y) - (H - 1);
                        let min_gap = if found_20 { GAP_TIERS[0] } else { GAP_TIERS[1] };
                        if self.actors_ok(team, ignore_id, px, py, min_gap)
                            && (((powder_mask >> 2) & HITBOX_POWDER_MASK) == 0 || self.free(px, py))
                        {
                            if self.actors_ok(team, ignore_id, px, py, GAP_TIERS[0]) {
                                return GAP_TIERS[0];
                            }
                            found_20 = true;
                        }
                    }
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        if found_20 { GAP_TIERS[1] } else { GAP_TIERS[2] }
    }

    /// Single-pass column sweep across all gap tiers (`40`, `20`, `8`) and optional mid-air
    /// fallback (`gap = 0`, no footing), touching each cell in each scanned column at most once.
    #[allow(clippy::type_complexity)]
    fn scan_all_tiers(
        &self,
        team: u8,
        ignore_id: Option<u8>,
        want_midair: bool,
    ) -> ([Vec<RespawnSpot>; 3], Option<(u16, u16, u16)>) {
        let mut tiers: [Vec<RespawnSpot>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut midair_best: Option<(u16, u16, u16)> = None;
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let y_min = y_lo.max((H - 1 + 2) as u16);
        let y_max = y_hi.min(self.state.h.saturating_sub(2));
        if y_min >= y_max {
            return (tiers, midair_best);
        }

        let mut footing = [false; MAX_H as usize];
        let mut x = x_lo;
        while x < x_hi {
            let px = i32::from(x) - W / 2;
            if px - 2 >= 0 && px + W + 2 <= gw {
                self.fill_column_footing(x, &mut footing);
                let mut col_found = [false; 3];
                let mut col_midair = false;
                let mut clear_run = 0u16;
                let mut powder_mask = 0u32;
                let r_start = y_min - (H - 1 + 2) as u16;
                let r_end = (y_max - 1) + 2;
                for r in r_start..=r_end {
                    if i32::from(r) >= gh {
                        break;
                    }
                    let (clear12, no_powder8) = self.row_12_scan(px, r);
                    powder_mask = (powder_mask << 1) | u32::from(!no_powder8);
                    if clear12 {
                        clear_run = clear_run.saturating_add(1);
                    } else {
                        clear_run = 0;
                    }
                    if r < y_min + 2 || clear_run < BOX_H {
                        continue;
                    }
                    let y = r - 2;
                    let py = i32::from(y) - (H - 1);
                    let need_any_footed = !col_found[0]
                        || (!col_found[1] && tiers[0].is_empty())
                        || (!col_found[2] && tiers[0].is_empty() && tiers[1].is_empty());
                    let need_mid = want_midair
                        && !col_midair
                        && tiers[0].is_empty()
                        && tiers[1].is_empty()
                        && tiers[2].is_empty();
                    if !need_any_footed && !need_mid {
                        break;
                    }
                    let footed = footing[usize::from(y)];
                    if !footed && !need_mid {
                        continue;
                    }
                    if !self.actors_ok(team, ignore_id, px, py, 0) {
                        continue;
                    }
                    if ((powder_mask >> 2) & HITBOX_POWDER_MASK) != 0 && !self.free(px, py) {
                        continue;
                    }
                    let ed = self.nearest_enemy_dist(team, ignore_id, x, y);
                    if need_mid {
                        col_midair = true;
                        let better = match midair_best {
                            None => true,
                            Some((bd, bx, _)) => ed > bd || (ed == bd && x < bx),
                        };
                        if better {
                            midair_best = Some((ed, x, y));
                        }
                    }
                    if need_any_footed && footed {
                        for ti in 0..3 {
                            if !col_found[ti] && i32::from(ed) >= GAP_TIERS[ti] {
                                col_found[ti] = true;
                                tiers[ti].push(RespawnSpot {
                                    x,
                                    y,
                                    enemy_dist: ed,
                                    sightline: false,
                                });
                            }
                        }
                        if col_found[0] {
                            break;
                        }
                    }
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        (tiers, midair_best)
    }

    /// Precomputes `has_footing(x, y)` for every row `y` in column `x` in one bottom-up pass.
    #[inline]
    fn fill_column_footing(&self, x: u16, out: &mut [bool; MAX_H as usize]) {
        let h = self.state.h;
        let w = usize::from(self.state.w);
        let ix = usize::from(x);
        let mut dist: u16 = u16::MAX;
        for y in (0..h).rev() {
            out[usize::from(y)] = dist <= FOOTING_DEPTH as u16;
            let c = self.state.cells[usize::from(y) * w + ix];
            let hazard = c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
                || self
                    .tables
                    .mat(c.mat)
                    .is_some_and(|p| p.contact_damage.is_some());
            if hazard {
                dist = u16::MAX;
            } else if matches!(self.info(c.mat).phase, Phase::Solid | Phase::Powder) {
                dist = 1;
            } else {
                dist = dist.saturating_add(1);
            }
        }
    }

    /// Scans the 12-wide row `(px-2..px+W+2, r)`:
    /// - `clear12`: no `Phase::Solid` and no contact-damage hazard in all 12 cells.
    /// - `no_powder8`: no `Phase::Powder` in the inner 8 hitbox columns `(px..px+W)`.
    #[inline]
    fn row_12_scan(&self, px: i32, r: u16) -> (bool, bool) {
        let row = usize::from(r) * usize::from(self.state.w);
        let x0 = (px - 2) as usize;
        let x1 = (px + W + 2) as usize;
        let mut no_powder8 = true;
        for (i, c) in self.state.cells[row + x0..row + x1].iter().enumerate() {
            let phase = self.info(c.mat).phase;
            if phase == Phase::Solid {
                return (false, false);
            }
            if c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
                || self
                    .tables
                    .mat(c.mat)
                    .is_some_and(|p| p.contact_damage.is_some())
            {
                return (false, false);
            }
            if phase == Phase::Powder && (2..2 + ARTIFICER_W as usize).contains(&i) {
                no_powder8 = false;
            }
        }
        (true, no_powder8)
    }

    /// True when all 12 cells `(px-2..px+W+2, r)` have no `Phase::Solid` and no contact-damage
    /// hazard (`BURNING`, `CHARGED`, or `contact_damage.is_some()`).
    #[inline]
    fn row_12_clear(&self, px: i32, r: u16) -> bool {
        self.row_12_scan(px, r).0
    }

    /// Skip the dense core while retaining space within the pull radius. Even a
    /// map-wide field leaves viable respawns. One body height is enough
    /// for the newly placed actor to stand clear of the centre.
    pub(super) fn inside_well_core(&self, x: i32, y: i32) -> bool {
        self.anchored_vortexes().any(|(at, radius, _, _)| {
            let r = i32::from(radius.min(ARTIFICER_H));
            (at.x - x).pow(2) + (at.y - y).pow(2) <= r * r
        })
    }

    /// Rule 3: no hitbox overlap with any standing Artificer, and Euclidean distance `>= gap`
    /// from every standing enemy.
    #[inline]
    fn actors_ok(&self, team: u8, ignore_id: Option<u8>, px: i32, py: i32, gap: i32) -> bool {
        let cx = px + W / 2;
        let cy = py + H / 2;
        if self.inside_well_core(cx, cy) {
            return false;
        }
        let gap2 = i64::from(gap) * i64::from(gap);
        for other in &self.state.artificers {
            if !other.standing() || ignore_id == Some(other.id) {
                continue;
            }
            let (ox, oy) = other.px();
            if px < ox + W && px + W > ox && py < oy + H && py + H > oy {
                return false;
            }
            if gap > 0 && is_enemy(team, other) {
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

        // Rule 3 before Rule 2 (cheap actor check avoids 216 cell reads when too close to enemies).
        if !self.actors_ok(team, ignore_id, px, py, gap) {
            return false;
        }

        // Rule 2: 12×18 box holds no Solid and no contact-damage hazard; 8×14 hitbox is free.
        for cy in (py - 2)..(py + H + 2) {
            if !self.row_12_clear(px, cy as u16) {
                return false;
            }
        }
        self.free(px, py)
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::tables::{ContactDamage, MatProps};
    use crate::{
        DamageKind, Level, MatId, MatchConfig, MatchInit, MatchMode, SeatInit, Sim, Tables, TeamId,
        TombstoneMask,
    };

    fn test_tables() -> Arc<Tables> {
        let mut t = Tables::minimal();
        let base = t.materials[0].clone();
        t.materials.push(MatProps {
            name: "sand".into(),
            phase: Phase::Powder,
            density: 150,
            ..base.clone()
        });
        t.materials.push(MatProps {
            name: "lava".into(),
            phase: Phase::Liquid,
            density: 200,
            contact_damage: Some(ContactDamage {
                hp_per_second: 12,
                kind: DamageKind::Burn,
                turn_cap: None,
            }),
            ..base
        });
        Arc::new(t)
    }

    fn ref_cell_hazard(sim: &Sim, x: i32, y: i32) -> bool {
        let (gw, gh) = (i32::from(sim.state.w), i32::from(sim.state.h));
        if x < 0 || y < 0 || x >= gw || y >= gh {
            return false;
        }
        let c = sim.state.cells[sim.idx(x as u16, y as u16)];
        c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
            || sim
                .tables
                .mat(c.mat)
                .is_some_and(|p| p.contact_damage.is_some())
    }

    fn ref_has_footing(sim: &Sim, x: u16, y: u16) -> bool {
        let ix = i32::from(x);
        let iy = i32::from(y);
        for d in 1..=FOOTING_DEPTH {
            let cy = iy + d;
            if cy >= i32::from(sim.state.h) {
                return false;
            }
            if ref_cell_hazard(sim, ix, cy) {
                return false;
            }
            if let Some(m) = sim.cell_mat(ix, cy)
                && matches!(sim.info(m).phase, Phase::Solid | Phase::Powder)
            {
                return true;
            }
        }
        false
    }

    fn ref_point_ok(sim: &Sim, team: u8, ignore_id: Option<u8>, x: u16, y: u16, gap: i32) -> bool {
        let (x_lo, x_hi, y_lo, y_hi) = sim.respawn_bounds();
        if x < x_lo || x >= x_hi || y < y_lo || y >= y_hi {
            return false;
        }
        let px = i32::from(x) - W / 2;
        let py = i32::from(y) - (H - 1);
        let (gw, gh) = (i32::from(sim.state.w), i32::from(sim.state.h));
        if px - 2 < 0 || px + W + 2 > gw || py - 2 < 0 || py + H + 2 > gh {
            return false;
        }
        for cy in (py - 2)..(py + H + 2) {
            for cx in (px - 2)..(px + W + 2) {
                if let Some(m) = sim.cell_mat(cx, cy)
                    && sim.info(m).phase == Phase::Solid
                {
                    return false;
                }
                if ref_cell_hazard(sim, cx, cy) {
                    return false;
                }
            }
        }
        if !sim.free(px, py) {
            return false;
        }
        sim.actors_ok(team, ignore_id, px, py, gap)
    }

    /// Dead-simple unoptimized brute-force reference for `respawn_spots_for` and
    /// `respawn_fallback_for` (M1 property check).
    fn ref_spots_and_fallback(
        sim: &Sim,
        team: u8,
        ignore_id: Option<u8>,
    ) -> (Vec<RespawnSpot>, (u16, u16)) {
        let (x_lo, x_hi, y_lo, y_hi) = sim.respawn_bounds();
        let mut spots: Vec<RespawnSpot> = Vec::new();
        for &gap in &GAP_TIERS {
            let mut found = Vec::new();
            let mut x = x_lo;
            while x < x_hi {
                for y in y_lo..y_hi {
                    if ref_has_footing(sim, x, y) && ref_point_ok(sim, team, ignore_id, x, y, gap) {
                        found.push(RespawnSpot {
                            x,
                            y,
                            enemy_dist: sim.nearest_enemy_dist(team, ignore_id, x, y),
                            sightline: false,
                        });
                        break;
                    }
                }
                x = x.saturating_add(SCAN_STRIDE);
            }
            if !found.is_empty() {
                spots = found;
                break;
            }
        }
        spots.sort_by(|a, b| b.enemy_dist.cmp(&a.enemy_dist).then(a.x.cmp(&b.x)));
        spots.truncate(MAX_SPOTS);
        for sp in &mut spots {
            sp.sightline = sim.has_enemy_sightline(team, ignore_id, sp.x, sp.y);
        }
        if let Some(&top) = spots.first() {
            return (spots, (top.x, top.y));
        }

        // Mid-air fallback (no footing, gap = 0).
        let mut best: Option<(u16, u16, u16)> = None;
        let mut x = x_lo;
        while x < x_hi {
            for y in y_lo..y_hi {
                if ref_point_ok(sim, team, ignore_id, x, y, 0) {
                    let ed = sim.nearest_enemy_dist(team, ignore_id, x, y);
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
        let fb = if let Some((_, x, y)) = best {
            (x, y)
        } else {
            (sim.state.w / 2, 16u16.min(sim.state.h.saturating_sub(1)))
        };
        (spots, fb)
    }

    #[test]
    fn respawn_optimized_matches_bruteforce_reference_across_maps() {
        let tables = test_tables();
        let (w, h) = (160u16, 120u16);
        let stone = MatId(1);
        let sand = MatId((tables.materials.len() - 2) as u8);
        let lava = MatId((tables.materials.len() - 1) as u8);

        for scenario in 0..8u64 {
            let mut lv = Level::flat(w, h);
            lv.cells.fill(MatId::AIR);
            lv.spawns = vec![(32, 60), (96, 65), (64, 55)];
            let mut flag_cells: Vec<(usize, CellFlags)> = Vec::new();
            let mut rng = 0xD1CE_5EED_0000_0001u64 ^ (scenario.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut next = || {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng
            };
            match scenario {
                0 => {
                    for x in 0..w {
                        for y in 95..h {
                            lv.cells[usize::from(y) * usize::from(w) + usize::from(x)] = stone;
                        }
                    }
                }
                1 => {
                    for x in 0..w {
                        for y in 10..h {
                            let r = next() % 100;
                            let mat = if y >= 100 {
                                if (x / 16) % 2 == 0 { stone } else { lava }
                            } else if r < 8 {
                                stone
                            } else if r < 22 {
                                sand
                            } else if r < 25 {
                                lava
                            } else {
                                MatId::AIR
                            };
                            let idx = usize::from(y) * usize::from(w) + usize::from(x);
                            lv.cells[idx] = mat;
                            if mat != MatId::AIR && r == 26 {
                                flag_cells.push((idx, CellFlags::BURNING));
                            }
                        }
                    }
                }
                2 => {}
                3 => {
                    lv.cells.fill(lava);
                }
                4 => {
                    for x in 20usize..50 {
                        lv.cells[70 * usize::from(w) + x] = stone;
                    }
                    for x in 80usize..120 {
                        lv.cells[80 * usize::from(w) + x] = stone;
                    }
                }
                _ => {
                    for x in 0..w {
                        let floor = 50 + (next() % 60) as u16;
                        for y in floor..h {
                            let m = if (next() % 5) == 0 { sand } else { stone };
                            lv.cells[usize::from(y) * usize::from(w) + usize::from(x)] = m;
                        }
                        if next() % 6 == 0 {
                            let hy = 30 + (next() % 50) as u16;
                            let idx = usize::from(hy) * usize::from(w) + usize::from(x);
                            lv.cells[idx] = sand;
                            flag_cells.push((idx, CellFlags::CHARGED));
                        }
                    }
                }
            }

            let seats: Vec<SeatInit> = (0..3u8)
                .map(|team| SeatInit {
                    team: TeamId(team),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                })
                .collect();
            let mut sim = Sim::new(
                tables.clone(),
                &MatchInit {
                    seed: 100 + scenario,
                    config: MatchConfig {
                        mode: MatchMode::Live,
                        ..MatchConfig::duel()
                    },
                    level: lv,
                    seats,
                },
            )
            .expect("valid sim");
            for (idx, flag) in flag_cells {
                sim.state.cells[idx].flags.insert(flag);
            }
            if scenario == 5 {
                sim.state.turn.tide = 30;
            }

            for wid in 0..3u8 {
                let id = ArtificerId(wid);
                let team = sim.state.artificers[usize::from(wid)].team;
                let mut got_spots = Vec::new();
                sim.respawn_spots(id, &mut got_spots);
                let got_fb = sim.respawn_fallback(id);
                let (ref_spots, ref_fb) = ref_spots_and_fallback(&sim, team, Some(wid));
                assert_eq!(
                    got_spots, ref_spots,
                    "scenario {scenario} wid {wid}: respawn_spots mismatch vs brute-force"
                );
                assert_eq!(
                    got_fb, ref_fb,
                    "scenario {scenario} wid {wid}: respawn_fallback mismatch vs brute-force"
                );
                let opt_gap = sim.active_gap_tier(team, Some(wid));
                let ref_gap = GAP_TIERS
                    .iter()
                    .copied()
                    .find(|&g| {
                        let (x_lo, x_hi, y_lo, y_hi) = sim.respawn_bounds();
                        let mut x = x_lo;
                        while x < x_hi {
                            for y in y_lo..y_hi {
                                if ref_has_footing(&sim, x, y)
                                    && ref_point_ok(&sim, team, Some(wid), x, y, g)
                                {
                                    return true;
                                }
                            }
                            x = x.saturating_add(SCAN_STRIDE);
                        }
                        false
                    })
                    .unwrap_or(GAP_TIERS[GAP_TIERS.len() - 1]);
                assert_eq!(
                    opt_gap, ref_gap,
                    "scenario {scenario} wid {wid}: active_gap_tier mismatch vs brute-force"
                );
            }
        }
    }
}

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
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, Cell, CellFlags, MatId, Phase};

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
/// Ground that holds: this many cells thick, and no more than that uneven under the feet.
const GROUND: i32 = 3;
/// How near something harmful may be to the ground somebody lands on: lava and acid creep.
const BESIDE: i32 = 2 * ARTIFICER_W as i32;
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

/// What somebody lands on who falls straight down, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Ground {
    /// As wide as the body, a few cells thick, and nothing harmful in it or right beside it.
    Good,
    /// It stops a fall, but is narrower or thinner than that: a stump, or what is left of a jar.
    Poor,
    /// Something harmful is in it or right beside it.
    Risky,
    /// The fall goes into something harmful, or out of the map.
    Bad,
}

/// The grounds that count as footing when they are near enough.
const FOOTINGS: usize = 3;

#[derive(Clone, Copy)]
struct Landing {
    ground: Ground,
    /// At most [`FOOTING_DEPTH`] below.
    near: bool,
}

/// What a sweep is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scan {
    /// The list to choose from.
    Spots,
    /// One place, even in the air.
    Fallback,
    /// Only the gap of the best spots.
    Gap,
}

/// Spots by ground and then by enemy gap, best first.
type Tiers = [Vec<RespawnSpot>; FOOTINGS * GAP_TIERS.len()];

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
        let (mut tier_spots, _) = self.scan_all_tiers(team, ignore_id, Scan::Spots);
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
        let (tier_spots, midair_best) = self.scan_all_tiers(team, ignore_id, Scan::Fallback);
        for spots in &tier_spots {
            if let Some(best) = spots
                .iter()
                .min_by(|a, b| b.enemy_dist.cmp(&a.enemy_dist).then_with(|| a.x.cmp(&b.x)))
            {
                return (best.x, best.y);
            }
        }
        if let Some((_, _, bx, by)) = midair_best {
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

    /// The active enemy gap (`40 → 20 → 8`): that of the best spots there are.
    fn active_gap_tier(&self, team: u8, ignore_id: Option<u8>) -> i32 {
        let (tiers, _) = self.scan_all_tiers(team, ignore_id, Scan::Gap);
        let best = tiers.iter().position(|spots| !spots.is_empty());
        GAP_TIERS[best.map_or(GAP_TIERS.len() - 1, |k| k % GAP_TIERS.len())]
    }

    /// Single-pass column sweep across all grounds and gap tiers, and for [`Scan::Fallback`] the least bad place
    /// in the air (ground, enemy distance, feet), if there is no footing anywhere. Each column gives its topmost
    /// spot of each tier. Tiers behind one that has spots may be incomplete.
    #[allow(clippy::type_complexity)]
    fn scan_all_tiers(
        &self,
        team: u8,
        ignore_id: Option<u8>,
        scan: Scan,
    ) -> (Tiers, Option<(Ground, u16, u16, u16)>) {
        let mut tiers = Tiers::default();
        let mut midair_best: Option<(Ground, u16, u16, u16)> = None;
        // The first tier that has spots: later ones no longer matter.
        let mut best = tiers.len();
        let (x_lo, x_hi, y_lo, y_hi) = self.respawn_bounds();
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let y_min = y_lo.max((H - 1 + 2) as u16); // py - 2 >= 0 => y >= 15
        let y_max = y_hi.min(self.state.h.saturating_sub(2)); // py + H + 2 <= h => y + 3 <= h
        if y_min >= y_max {
            return (tiers, midair_best);
        }

        let none = Landing {
            ground: Ground::Bad,
            near: false,
        };
        let mut landings = [none; MAX_H as usize];
        let mut x = x_lo;
        while x < x_hi {
            let px = i32::from(x) - W / 2;
            if px - 2 >= 0 && px + W + 2 <= gw {
                // The best ground in this column. One behind the best tier so far cannot matter any more.
                let col_best = self.fill_column_landings(px, y_min, &mut landings) as usize;
                if best < tiers.len() && col_best * GAP_TIERS.len() > best {
                    x = x.saturating_add(SCAN_STRIDE);
                    continue;
                }
                let mut col_found = [false; FOOTINGS * GAP_TIERS.len()];
                let mut col_midair = None;
                let mut clear_run = 0u16;
                let mut powder_mask = 0u32;
                let r_start = y_min - (H - 1 + 2) as u16;
                let r_end = (y_max - 1) + 2;
                for r in r_start..=r_end {
                    // Nothing further down can be better than its best ground at the widest gap.
                    let done = col_found.get(col_best * GAP_TIERS.len()) == Some(&true);
                    if i32::from(r) >= gh || done {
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
                    let Landing { ground, near } = landings[usize::from(y)];
                    let tier = ground as usize * GAP_TIERS.len();
                    let footed = near && tier <= best && col_found.get(tier) == Some(&false);
                    let need_mid = scan == Scan::Fallback
                        && best == tiers.len()
                        && col_midair.is_none_or(|g| ground < g);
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
                        col_midair = Some(ground);
                        let better = midair_best.is_none_or(|(bg, bd, bx, _)| {
                            (ground, u16::MAX - ed, x) < (bg, u16::MAX - bd, bx)
                        });
                        if better {
                            midair_best = Some((ground, ed, x, y));
                        }
                    }
                    if !footed {
                        continue;
                    }
                    for (gap, k) in GAP_TIERS.iter().zip(tier..) {
                        if !col_found[k] && i32::from(ed) >= *gap {
                            col_found[k] = true;
                            best = best.min(k);
                            tiers[k].push(RespawnSpot {
                                x,
                                y,
                                enemy_dist: ed,
                                sightline: false,
                            });
                        }
                    }
                    if scan == Scan::Gap && best == 0 {
                        return (tiers, midair_best);
                    }
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        (tiers, midair_best)
    }

    /// Where a body whose left edge is `px` lands from every row of feet, in one pass from the bottom up to row
    /// `from`. Returns the best ground that is near enough to stand on, or [`Ground::Bad`].
    fn fill_column_landings(
        &self,
        px: i32,
        from: u16,
        out: &mut [Landing; MAX_H as usize],
    ) -> Ground {
        let mut best = Ground::Bad;
        let mut ground = Ground::Bad;
        let mut dist = u16::MAX;
        let mut blocked = false;
        for y in (from..self.state.h).rev() {
            let row = i32::from(y);
            let (harmful, blocks) = self.body_row(px, row);
            if blocked && !blocks {
                (ground, dist) = (self.ground_at(px, row + 1), 1);
                best = best.min(ground);
            }
            out[usize::from(y)] = Landing {
                ground,
                near: dist <= FOOTING_DEPTH as u16,
            };
            if harmful {
                (ground, dist) = (Ground::Bad, u16::MAX);
            } else {
                dist = dist.saturating_add(1);
            }
            blocked = blocks;
        }
        best
    }

    /// Whether the row `y` harms a body whose left edge is `px`, and otherwise whether it holds it.
    fn body_row(&self, px: i32, y: i32) -> (bool, bool) {
        let (mut run, mut some) = (0, false);
        for c in self.row(px, px + W, y) {
            if self.hurts(c) {
                return (true, false);
            }
            let phase = self.info(c.mat).phase;
            run = if phase == Phase::Solid { run + 1 } else { 0 };
            some |= matches!(phase, Phase::Solid | Phase::Powder);
        }
        let holds = |x| self.artificer_blocks(x, y);
        (false, run == W || (some && (px..px + W).any(holds)))
    }

    /// What the ground is like whose topmost row under the body is `top`. Bounded: 8 columns and one box.
    fn ground_at(&self, px: i32, top: i32) -> Ground {
        let mut rows = top - H..top + 2 * GROUND;
        if rows.any(|y| (self.row(px - BESIDE, px + W + BESIDE, y).iter()).any(|c| self.hurts(c))) {
            return Ground::Risky;
        }
        let holds = |x: i32| {
            let first = (top..=top + GROUND).find(|&y| self.artificer_blocks(x, y));
            first.is_some_and(|y| (y..y + GROUND).all(|y| self.blocks(x, y)))
        };
        if (px..px + W).all(holds) {
            Ground::Good
        } else {
            Ground::Poor
        }
    }

    /// The cells `x0..x1` of row `y` that are on the map.
    fn row(&self, x0: i32, x1: i32, y: i32) -> &[Cell] {
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        let (x0, x1) = (x0.clamp(0, w), x1.clamp(0, w));
        if !(0..h).contains(&y) || x0 >= x1 {
            return &[];
        }
        let at = (y * w) as usize;
        &self.state.cells[at + x0 as usize..at + x1 as usize]
    }

    /// Whether a cell hurts whoever touches it.
    #[inline]
    fn hurts(&self, c: &Cell) -> bool {
        let marked = c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED);
        marked
            || (c.mat != MatId::AIR
                && (self.tables.mat(c.mat)).is_some_and(|p| p.contact_damage.is_some()))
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
        DamageKind, Level, MatchConfig, MatchInit, MatchMode, SeatInit, Sim, Tables, TeamId,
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
                per_tick: 6,
                kind: DamageKind::Burn,
            }),
            ..base
        });
        Arc::new(t)
    }

    fn ref_cell_hazard(sim: &Sim, x: i32, y: i32) -> bool {
        sim.row(x, x + 1, y).iter().any(|c| sim.hurts(c))
    }

    /// Falls row by row, as a body does.
    fn ref_landing(sim: &Sim, x: u16, y: u16) -> (Ground, bool) {
        let px = i32::from(x) - W / 2;
        let y = i32::from(y);
        for row in y + 1..i32::from(sim.state.h) {
            if (px..px + W).any(|x| ref_cell_hazard(sim, x, row)) {
                return (Ground::Bad, false);
            }
            if (px..px + W).any(|x| sim.artificer_blocks(x, row)) {
                return (sim.ground_at(px, row), row - y <= FOOTING_DEPTH);
            }
        }
        (Ground::Bad, false)
    }

    /// The tier of a footing and the gap that goes with it, best first.
    fn ref_tiers() -> impl Iterator<Item = (Ground, i32)> {
        [Ground::Good, Ground::Poor, Ground::Risky]
            .into_iter()
            .flat_map(|g| GAP_TIERS.map(|gap| (g, gap)))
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
        for (ground, gap) in ref_tiers() {
            let mut found = Vec::new();
            let mut x = x_lo;
            while x < x_hi {
                for y in y_lo..y_hi {
                    if ref_landing(sim, x, y) == (ground, true)
                        && ref_point_ok(sim, team, ignore_id, x, y, gap)
                    {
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

        // No footing: the least bad place in the air, for each column its topmost of each ground.
        let mut best: Option<(Ground, u16, u16, u16)> = None;
        let mut x = x_lo;
        while x < x_hi {
            let mut column = None;
            for y in y_lo..y_hi {
                let (ground, _) = ref_landing(sim, x, y);
                if column.is_none_or(|g| ground < g) && ref_point_ok(sim, team, ignore_id, x, y, 0)
                {
                    column = Some(ground);
                    let ed = sim.nearest_enemy_dist(team, ignore_id, x, y);
                    let here = (ground, u16::MAX - ed, x, y);
                    best = Some(best.map_or(here, |b| b.min(here)));
                }
            }
            x = x.saturating_add(SCAN_STRIDE);
        }
        let fb = if let Some((_, _, x, y)) = best {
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
                let ref_gap = ref_tiers()
                    .find(|&(ground, gap)| {
                        let (x_lo, x_hi, y_lo, y_hi) = sim.respawn_bounds();
                        (x_lo..x_hi).step_by(usize::from(SCAN_STRIDE)).any(|x| {
                            (y_lo..y_hi).any(|y| {
                                ref_landing(&sim, x, y) == (ground, true)
                                    && ref_point_ok(&sim, team, Some(wid), x, y, gap)
                            })
                        })
                    })
                    .map_or(GAP_TIERS[GAP_TIERS.len() - 1], |(_, gap)| gap);
                assert_eq!(
                    opt_gap, ref_gap,
                    "scenario {scenario} wid {wid}: active_gap_tier mismatch vs brute-force"
                );
            }
        }
    }
}

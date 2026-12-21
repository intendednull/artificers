//! Unified hole-free terrain stamp helper (`terrain-flux-spec.md` §2, §3.3):
//! one set of exact integer shapes × one set of cell rules, bounding-box row scans,
//! deterministic `cell_rng`, and the unified INV-6 / `keep_out` guard.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::ca::cell_rng;
use crate::rng::mix64;
use crate::trig::{Q14, isqrt};
use crate::{ARTIFICER_H, ARTIFICER_W, MatId, Phase, Px, SimEvent, StampKind};

/// Minimum INV-6 guard margin around any living Artificer's hitbox for Solid `Fill` / `Transmute`.
pub(super) const SOLID_GUARD_PX: i32 = 2;

/// Exact integer shape stamped onto the grid (`terrain-flux-spec.md` §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum StampShape {
    Disc {
        cx: i32,
        cy: i32,
        r: u16,
    },
    /// Trailing half-disc (`dot <= 0` along `(dx, dy)` in Q14), used by `Behaviour::Burrow` so
    /// carving never erases unvisited cells ahead of the burrow head.
    HalfDisc {
        cx: i32,
        cy: i32,
        dx: i32,
        dy: i32,
        r: u16,
    },
    Ring {
        cx: i32,
        cy: i32,
        r_outer: u16,
        thickness: u16,
    },
    Corridor {
        ox: i32,
        oy: i32,
        dx: i32,
        dy: i32,
        len: u16,
        width: u16,
    },
    Column {
        x0: i32,
        x1: i32,
        y_top: i32,
        y_bot: i32,
    },
    /// Vertical shatter fissure (`DeliveryKind::Fault`, §4.4): `len × width` straight down from
    /// `(cx, y_top)`, centreline jittered deterministically by the row hash.
    FaultColumn {
        cx: i32,
        y_top: i32,
        len: u16,
        width: u16,
    },
}

/// Cell rule applied to every cell inside a [`StampShape`] (`terrain-flux-spec.md` §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum StampRule {
    Fill {
        mat: MatId,
        /// Caster's team id (`None` if unknown), for rival-team `keep_out` (§3.3).
        caster_team: Option<u8>,
    },
    Erase {
        power: u8,
    },
    Shatter {
        power: u8,
    },
    Transmute {
        mat: MatId,
    },
}

impl StampRule {
    pub(super) fn event_kind(self) -> (StampKind, MatId) {
        match self {
            StampRule::Fill { mat, .. } => (StampKind::Fill, mat),
            StampRule::Erase { .. } => (StampKind::Erase, MatId::AIR),
            StampRule::Shatter { .. } => (StampKind::Shatter, MatId::AIR),
            StampRule::Transmute { mat } => (StampKind::Transmute, mat),
        }
    }
}

/// Exact Q14 integer test for corridor membership: `0 <= dot <= len` and `|cross| <= width / 2`.
#[inline]
pub(super) fn corridor_contains(
    (ox, oy): (i32, i32),
    (dx, dy): (i32, i32),
    len: u16,
    width: u16,
    (x, y): (i32, i32),
) -> bool {
    let rx = i64::from(x - ox);
    let ry = i64::from(y - oy);
    let ux = i64::from(dx);
    let uy = i64::from(dy);
    let q = i64::from(Q14);
    let dot = rx * ux + ry * uy;
    if dot < 0 || dot >= i64::from(len) * q {
        return false;
    }
    let cross = (rx * uy - ry * ux).abs();
    let half_q14 = i64::from(width.max(1)) * q / 2;
    cross <= half_q14
}

/// Deterministic centreline jitter for [`StampShape::FaultColumn`] in `-3..=+3` px, changing every
/// 4 rows so the fissure reads as a jagged seismic crack.
#[inline]
fn fault_jitter(key: u64, row: i32) -> i32 {
    let band = u64::try_from(row.max(0) / 4).unwrap_or(0);
    (mix64(key ^ (band.wrapping_mul(0x9E37_79B9_7F4A_7C15))) % 7) as i32 - 3
}

impl Sim {
    /// Whether `(x, y)` is protected by the Solid `Fill` guard: inside any living Artificer's
    /// hitbox grown by `SOLID_GUARD_PX` (2 px), or grown by `keep_out` px for rival teams (§3.3).
    /// Artificers whose id bit is set in `rider_mask` allow flush footing (`y >= py + H`) when
    /// `keep_out == 0` (or same team) so rising Pillars carry them smoothly without a gap.
    pub(super) fn solid_guarded(
        &self,
        x: i32,
        y: i32,
        keep_out: u8,
        caster_team: Option<u8>,
        rider_mask: u16,
    ) -> bool {
        let w_px = i32::from(ARTIFICER_W);
        let h_px = i32::from(ARTIFICER_H);
        self.state.artificers.iter().any(|w| {
            if !w.alive {
                return false;
            }
            let is_rival = caster_team.is_none_or(|team| w.team != team);
            let rival_pad = if is_rival { i32::from(keep_out) } else { 0 };
            let (px, py) = w.px();
            if rival_pad > SOLID_GUARD_PX {
                x >= px - rival_pad
                    && x < px + w_px + rival_pad
                    && y >= py - rival_pad
                    && y < py + h_px + rival_pad
            } else if w.id < 16 && (rider_mask & (1u16 << w.id)) != 0 {
                // Carried rider: zero overlap with the hitbox; flush footing allowed at y >= py + H.
                x >= px && x < px + w_px && y >= py && y < py + h_px
            } else {
                x >= px - SOLID_GUARD_PX
                    && x < px + w_px + SOLID_GUARD_PX
                    && y >= py - SOLID_GUARD_PX
                    && y < py + h_px + SOLID_GUARD_PX
            }
        })
    }

    /// Whether `(x, y)` (already on the grid) may be overwritten by `Fill(mat)` per §2:
    /// - Solid / Powder fills Air, Gas, and Liquid.
    /// - Liquid fills Air and Gas only.
    /// - Gas / Energy fills Air only.
    #[inline]
    pub(super) fn fill_cell_open(&self, mat: MatId, cur: MatId) -> bool {
        if cur == MatId::AIR {
            return true;
        }
        let cur_phase = self.mats[usize::from(cur.0)].phase;
        match self.mats[usize::from(mat.0)].phase {
            Phase::Solid | Phase::Powder => matches!(cur_phase, Phase::Gas | Phase::Liquid),
            Phase::Liquid => cur_phase == Phase::Gas,
            Phase::Gas | Phase::Energy => false,
        }
    }

    /// Applies one `Shatter` cell write at `(ux, uy)` (caller already verified power/graded rule).
    #[inline]
    pub(super) fn apply_shatter_cell(&mut self, ux: u16, uy: u16, rr: u64) {
        let cur = self.state.cells[self.idx(ux, uy)].mat;
        let ci = usize::from(cur.0);
        if self.mats[ci].phase == Phase::Solid
            && self.mats[ci].hardness < u8::MAX
            && let Some(rubble) = self.mats[ci].rubble
        {
            // 30% Air cracks, 70% live falling rubble (§2).
            let next = if (rr % 10) < 3 { MatId::AIR } else { rubble };
            let fresh = self.new_cell(next, rr);
            self.put(ux, uy, fresh);
        } else if cur != MatId::AIR {
            self.wake(ux, uy);
        }
    }

    /// Applies one [`StampRule`] to grid cell `(ux, uy)`.
    pub(super) fn apply_stamp_cell(
        &mut self,
        ux: u16,
        uy: u16,
        rule: StampRule,
        rider_mask: u16,
        key: u64,
    ) {
        let cur = self.state.cells[self.idx(ux, uy)].mat;
        match rule {
            StampRule::Fill { mat, caster_team } => {
                let mi = usize::from(mat.0);
                if !self.mats[mi].valid {
                    return;
                }
                let mat_phase = self.mats[mi].phase;
                if cur != MatId::AIR {
                    let cur_phase = self.mats[usize::from(cur.0)].phase;
                    let open = match mat_phase {
                        Phase::Solid | Phase::Powder => {
                            matches!(cur_phase, Phase::Gas | Phase::Liquid)
                        }
                        Phase::Liquid => cur_phase == Phase::Gas,
                        Phase::Gas | Phase::Energy => false,
                    };
                    if !open {
                        return;
                    }
                }
                if mat_phase == Phase::Solid {
                    let keep_out = self.mats[mi].keep_out;
                    if self.solid_guarded(
                        i32::from(ux),
                        i32::from(uy),
                        keep_out,
                        caster_team,
                        rider_mask,
                    ) {
                        return;
                    }
                }
                let fresh = self.new_cell(mat, cell_rng(key, ux, uy));
                self.put(ux, uy, fresh);
            }
            StampRule::Erase { power } => {
                if cur != MatId::AIR {
                    let ci = usize::from(cur.0);
                    if matches!(self.mats[ci].phase, Phase::Solid | Phase::Powder)
                        && self.mats[ci].hardness < u8::MAX
                        && self.mats[ci].hardness <= power
                    {
                        let air = self.new_cell(MatId::AIR, cell_rng(key, ux, uy));
                        self.put(ux, uy, air);
                    }
                }
            }
            StampRule::Shatter { power } => {
                let ci = usize::from(cur.0);
                if self.mats[ci].phase == Phase::Solid
                    && self.mats[ci].hardness < u8::MAX
                    && self.mats[ci].hardness <= power
                    && self.mats[ci].rubble.is_some()
                {
                    let rr = cell_rng(key, ux, uy);
                    self.apply_shatter_cell(ux, uy, rr);
                } else if cur != MatId::AIR {
                    self.wake(ux, uy);
                }
            }
            StampRule::Transmute { mat } => {
                let mi = usize::from(mat.0);
                if !self.mats[mi].valid || cur == MatId::AIR || cur == mat {
                    return;
                }
                let ci = usize::from(cur.0);
                let cur_phase = self.mats[ci].phase;
                if self.mats[ci].hardness == u8::MAX
                    || !matches!(cur_phase, Phase::Solid | Phase::Powder | Phase::Liquid)
                {
                    return;
                }
                // §2 + §3.3: 2 px INV-6 guard when turning non-solid cells into Solid; keep-out
                // does not apply to Transmute. Existing Solids stay transmutable even near feet.
                if self.mats[mi].phase == Phase::Solid
                    && cur_phase != Phase::Solid
                    && self.solid_guarded(i32::from(ux), i32::from(uy), 0, None, 0)
                {
                    return;
                }
                let fresh = self.new_cell(mat, cell_rng(key, ux, uy));
                self.put(ux, uy, fresh);
            }
        }
    }

    /// One stamped cell with a Fill fast path: filling a cell that already has the fill
    /// material is a no-op in `apply_stamp_cell`, so skip the call and its checks.
    #[inline]
    fn stamp_cell(&mut self, x: u16, y: u16, rule: StampRule, rider_mask: u16, key: u64) {
        // Filling a cell with the same non-air material is a no-op (fill_cell_open rejects
        // every phase when cur == mat). Air is special: filling Air onto Air still rewrites
        // the cell via new_cell/put, so never skip mat == Air.
        if let StampRule::Fill { mat, .. } = rule
            && mat != MatId::AIR
            && self.state.cells[self.idx(x, y)].mat == mat
        {
            return;
        }
        self.apply_stamp_cell(x, y, rule, rider_mask, key);
    }

    /// Resolve the exact union of a tick's nib positions in row order.
    /// An oversized brush used to revisit almost every cell twelve times.
    /// Even a folded stroke never bridges a gap in the stamped material.
    pub(super) fn stamp_stroke(
        &mut self,
        pts: &[(u16, u16)],
        radius: u8,
        rule: StampRule,
        key: u64,
    ) {
        let r = i32::from(radius);
        let (max_x, max_y) = (i32::from(self.state.w) - 1, i32::from(self.state.h) - 1);
        let mut spans = [(0, 0); 12];
        for part in pts.chunks(spans.len()) {
            let top = i32::from(part.iter().map(|p| p.1).min().unwrap_or(0));
            let bottom = i32::from(part.iter().map(|p| p.1).max().unwrap_or(0));
            for y in (top - r).max(0)..=(bottom + r).min(max_y) {
                let mut used = 0;
                for &(x, cy) in part {
                    let rem = r * r - (i32::from(cy) - y).pow(2);
                    if rem < 0 {
                        continue;
                    }
                    let reach = rem.isqrt();
                    spans[used] = (
                        (i32::from(x) - reach).max(0),
                        (i32::from(x) + reach).min(max_x),
                    );
                    used += 1;
                }
                spans[..used].sort_unstable();
                let mut next = 0;
                for &(from, to) in &spans[..used] {
                    for x in from.max(next)..=to {
                        self.stamp_cell(x as u16, y as u16, rule, 0, key);
                    }
                    next = next.max(to + 1);
                }
            }
        }
    }

    /// Executes one hole-free stamp (`shape × rule`) over the grid via an exact-integer
    /// bounding-box row scan.
    pub(super) fn stamp(&mut self, shape: StampShape, rule: StampRule, key: u64) {
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        match shape {
            StampShape::Disc { cx, cy, r } => {
                let rad = i32::from(r);
                let r2 = i64::from(rad) * i64::from(rad);
                let (x0, x1) = ((cx - rad).max(0), (cx + rad).min(gw - 1));
                let (y0, y1) = ((cy - rad).max(0), (cy + rad).min(gh - 1));
                for y in y0..=y1 {
                    let dy = i64::from(y - cy);
                    let rem = r2 - dy * dy;
                    if rem < 0 {
                        continue;
                    }
                    let lim = isqrt(rem as u64) as i32;
                    for x in (cx - lim).max(x0)..=(cx + lim).min(x1) {
                        self.stamp_cell(x as u16, y as u16, rule, 0, key);
                    }
                }
            }
            StampShape::HalfDisc { cx, cy, dx, dy, r } => {
                let rad = i32::from(r);
                let r2 = i64::from(rad) * i64::from(rad);
                let (ux, uy) = (i64::from(dx), i64::from(dy));
                let (x0, x1) = ((cx - rad).max(0), (cx + rad).min(gw - 1));
                let (y0, y1) = ((cy - rad).max(0), (cy + rad).min(gh - 1));
                for y in y0..=y1 {
                    let ry = i64::from(y - cy);
                    let rem = r2 - ry * ry;
                    if rem < 0 {
                        continue;
                    }
                    let lim = isqrt(rem as u64) as i32;
                    for x in (cx - lim).max(x0)..=(cx + lim).min(x1) {
                        let rx = i64::from(x - cx);
                        if rx * ux + ry * uy <= 0 {
                            self.stamp_cell(x as u16, y as u16, rule, 0, key);
                        }
                    }
                }
            }
            StampShape::Ring {
                cx,
                cy,
                r_outer,
                thickness,
            } => {
                let ro = i32::from(r_outer);
                let ri = i32::from(r_outer.saturating_sub(thickness));
                let ro2 = i64::from(ro) * i64::from(ro);
                let ri2 = i64::from(ri) * i64::from(ri);
                let (x0, x1) = ((cx - ro).max(0), (cx + ro).min(gw - 1));
                let (y0, y1) = ((cy - ro).max(0), (cy + ro).min(gh - 1));
                for y in y0..=y1 {
                    let dy = i64::from(y - cy);
                    let rem = ro2 - dy * dy;
                    if rem < 0 {
                        continue;
                    }
                    let lim = isqrt(rem as u64) as i32;
                    for x in (cx - lim).max(x0)..=(cx + lim).min(x1) {
                        if ri == 0 {
                            self.stamp_cell(x as u16, y as u16, rule, 0, key);
                            continue;
                        }
                        let dx = i64::from(x - cx);
                        if dx * dx + dy * dy > ri2 {
                            self.stamp_cell(x as u16, y as u16, rule, 0, key);
                        }
                    }
                }
            }
            StampShape::Corridor {
                ox,
                oy,
                dx,
                dy,
                len,
                width,
            } => {
                let end_x = ox + dx * i32::from(len) / Q14;
                let end_y = oy + dy * i32::from(len) / Q14;
                let pad = i32::from(width) / 2 + 2;
                let (x0, x1) = (
                    (ox.min(end_x) - pad).max(0),
                    (ox.max(end_x) + pad).min(gw - 1),
                );
                let (y0, y1) = (
                    (oy.min(end_y) - pad).max(0),
                    (oy.max(end_y) + pad).min(gh - 1),
                );
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        if corridor_contains((ox, oy), (dx, dy), len, width, (x, y)) {
                            self.stamp_cell(x as u16, y as u16, rule, 0, key);
                        }
                    }
                }
            }
            StampShape::Column {
                x0,
                x1,
                y_top,
                y_bot,
            } => {
                let (x0, x1) = (x0.max(0), x1.min(gw - 1));
                let (y0, y1) = (y_top.max(0), y_bot.min(gh - 1));
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        self.stamp_cell(x as u16, y as u16, rule, 0, key);
                    }
                }
            }
            StampShape::FaultColumn {
                cx,
                y_top,
                len,
                width,
            } => {
                let half_lo = i32::from(width.max(1)) / 2;
                let half_hi = i32::from(width.max(1)) - 1 - half_lo;
                let y_start = y_top.max(0);
                let y_end = (y_top + i32::from(len) - 1).min(gh - 1);
                for y in y_start..=y_end {
                    let row_cx = cx + fault_jitter(key, y - y_top);
                    let x0 = (row_cx - half_lo).max(0);
                    let x1 = (row_cx + half_hi).min(gw - 1);
                    for x in x0..=x1 {
                        self.stamp_cell(x as u16, y as u16, rule, 0, key);
                    }
                }
            }
        }
    }

    /// Emits the single [`SimEvent::Stamp`] describing a [`StampShape`] + [`StampRule`].
    pub(super) fn emit_stamp_event(
        &self,
        shape: StampShape,
        rule: StampRule,
        out: &mut Vec<SimEvent>,
    ) {
        let (kind, mat) = rule.event_kind();
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let (at, to, size) = match shape {
            StampShape::Disc { cx, cy, r } | StampShape::HalfDisc { cx, cy, r, .. } => {
                (Px { x: cx, y: cy }, Px { x: cx, y: cy }, r)
            }
            StampShape::Ring {
                cx, cy, r_outer, ..
            } => (Px { x: cx, y: cy }, Px { x: cx, y: cy }, r_outer),
            StampShape::Corridor {
                ox,
                oy,
                dx,
                dy,
                len,
                width,
            } => (
                Px { x: ox, y: oy },
                Px {
                    x: ox + dx * i32::from(len) / Q14,
                    y: oy + dy * i32::from(len) / Q14,
                },
                width,
            ),
            StampShape::Column {
                x0,
                x1,
                y_top,
                y_bot,
            } => {
                let cx = (x0 + x1) / 2;
                let width = u16::try_from((x1 - x0 + 1).max(0)).unwrap_or(u16::MAX);
                (Px { x: cx, y: y_bot }, Px { x: cx, y: y_top }, width)
            }
            StampShape::FaultColumn {
                cx,
                y_top,
                len,
                width,
            } => (
                Px {
                    x: cx.clamp(0, gw - 1),
                    y: y_top.clamp(0, gh - 1),
                },
                Px {
                    x: cx.clamp(0, gw - 1),
                    y: (y_top + i32::from(len)).clamp(0, gh - 1),
                },
                width,
            ),
        };
        out.push(SimEvent::Stamp {
            kind,
            at,
            to,
            size,
            mat,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchInit, Tables};
    use std::sync::Arc;

    #[test]
    fn wide_folded_and_clipped_brush_batches_equal_the_individual_nibs() {
        let t = Arc::new(Tables::phase1_stub());
        let level = MatchInit::duel(43, &t);
        let source = Sim::new(t, &level).unwrap();
        for r in [1, 5, 16, 53, 196, 255] {
            let mut batch = source.clone();
            let mut reference = source.clone();
            let pts = [
                (0, 4),
                (1, 5),
                (2, 5),
                (3, 4),
                (4, 4),
                (5, 5),
                (6, 4),
                (7, 4),
                (7, 3),
                (6, 2),
                (5, 2),
                (6, 2),
            ];
            let rule = StampRule::Fill {
                mat: MatId(1),
                caster_team: None,
            };
            batch.stamp_stroke(&pts, r, rule, 9);
            for (x, y) in pts {
                reference.stamp(
                    StampShape::Disc {
                        cx: x.into(),
                        cy: y.into(),
                        r: r.into(),
                    },
                    rule,
                    9,
                );
            }
            assert_eq!(batch.cells(), reference.cells());
            assert_eq!(batch.state_hash(), reference.state_hash());
        }
    }

    /// Filling Air onto Air rewrites cells (new shade/flags) exactly like calling
    /// `apply_stamp_cell` for every disc cell; `stamp_cell` must not skip mat == Air.
    #[test]
    fn fill_air_on_air_matches_apply_stamp_cell() {
        let tables = Arc::new(Tables::phase1_stub());
        let init = MatchInit::duel(7, &tables);
        let base = Sim::new(tables, &init).unwrap();
        let mut stamped = base.clone();
        let mut direct = base;
        let shape = StampShape::Disc {
            cx: 20,
            cy: 20,
            r: 2,
        };
        let rule = StampRule::Fill {
            mat: MatId::AIR,
            caster_team: None,
        };
        let key = 12_345;
        stamped.stamp(shape, rule, key);
        for y in 18..=22u16 {
            for x in 18..=22u16 {
                let (dx, dy) = (i32::from(x) - 20, i32::from(y) - 20);
                if dx * dx + dy * dy <= 4 {
                    direct.apply_stamp_cell(x, y, rule, 0, key);
                }
            }
        }
        assert_eq!(stamped.cells(), direct.cells());
        assert_eq!(stamped.state_hash(), direct.state_hash());
    }
}

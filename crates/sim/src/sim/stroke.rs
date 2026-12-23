//! Pure stroke planning, radial/map clamping, half-pixel ink budgeting, and live stroke side-table
//! (`terrain-flux-spec.md` §5.2–§5.4).
//!
//! One pure function ([`plan_stroke`]) is shared by the sim's `Mode::Pen` body, the client's
//! preview overlay, and the ink gauge so preview and execution can never drift.

use serde::{Deserialize, Serialize};

use super::Sim;
use crate::tables::DeliveryKind;
use crate::trig::{Q14, cos, isqrt, sin};
use crate::{ArtificerId, Px, RejectReason, STROKE_MAX_INK, STROKE_MAX_PTS, Stroke};

/// The exact, clamped, ink-truncated polyline produced by [`plan_stroke`] (`terrain-flux-spec.md`
/// §5.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStroke {
    /// Clamped and ink-truncated waypoints (at most 16).
    pub waypoints: Vec<(u16, u16)>,
    /// Exact 8-connected Bresenham pixel centres along the planned stroke, truncated at
    /// `ink_budget_half`. Every step from `pixels[i - 1]` to `pixels[i]` costs `2` half-pixels
    /// (cardinal) or `3` half-pixels (diagonal).
    pub pixels: Vec<(u16, u16)>,
    /// Ink spent in half-pixels (`<= ink_budget_half`).
    pub ink_used_half: u32,
    /// Effective ink budget in half-pixels (`2 * ink.min(STROKE_MAX_INK)`).
    pub ink_budget_half: u32,
    /// Whether ink ran out before reaching the last clamped waypoint.
    pub truncated: bool,
    /// Unit Q14 direction along the final drawn segment (for trigger firing at the end point).
    pub end_dir: (i16, i16),
}

/// One active painted stroke in sim state (`terrain-flux-spec.md` §5.3, INV-8: at most `MAX_LIVE_STROKES`).
/// Freed when its owning `Mode::Pen` body finishes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LiveStroke {
    /// Matches the owning `Body::id`.
    pub id: u32,
    /// Planned Bresenham pixel centres (`<= STROKE_MAX_INK + 1`), each beside the last.
    #[serde(with = "steps")]
    pub pts: Vec<(u16, u16)>,
}

/// A planned stroke on the wire: its first pixel, then one of eight directions per step, two to a
/// byte. Six players with a hundred strokes each would otherwise fill a snapshot by themselves.
mod steps {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser};

    const WAYS: [(i32, i32); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    /// Fills the last byte of an odd number of steps.
    const NONE: u8 = 8;

    pub fn serialize<S: Serializer>(pts: &[(u16, u16)], s: S) -> Result<S::Ok, S::Error> {
        let mut packed: Vec<u8> = Vec::with_capacity(pts.len() / 2);
        for (i, pair) in pts.windows(2).enumerate() {
            let step = (
                i32::from(pair[1].0) - i32::from(pair[0].0),
                i32::from(pair[1].1) - i32::from(pair[0].1),
            );
            let way =
                WAYS.iter()
                    .position(|w| *w == step)
                    .ok_or_else(|| ser::Error::custom("a gap in a stroke"))? as u8;
            if i % 2 == 0 {
                packed.push(way | NONE << 4);
            } else if let Some(last) = packed.last_mut() {
                *last = *last & 15 | way << 4;
            }
        }
        (pts.first(), packed).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u16, u16)>, D::Error> {
        let (first, packed) = <(Option<(u16, u16)>, Vec<u8>)>::deserialize(d)?;
        let bad = || de::Error::custom("a broken stroke");
        let Some(mut at) = first else {
            return if packed.is_empty() {
                Ok(Vec::new())
            } else {
                Err(bad())
            };
        };
        if packed.len() > usize::from(crate::STROKE_MAX_INK) {
            return Err(bad());
        }
        let mut pts = vec![at];
        for (i, byte) in packed.iter().enumerate() {
            for way in [byte & 15, byte >> 4] {
                if way == NONE && i + 1 == packed.len() && way == byte >> 4 {
                    break;
                }
                let (dx, dy) = *WAYS.get(usize::from(way)).ok_or_else(bad)?;
                let step = |v: u16, d: i32| u16::try_from(i32::from(v) + d).map_err(|_| bad());
                at = (step(at.0, dx)?, step(at.1, dy)?);
                pts.push(at);
            }
        }
        Ok(pts)
    }

    #[cfg(test)]
    mod tests {
        use super::super::LiveStroke;

        #[test]
        fn a_stroke_survives_the_wire_in_an_eighth_of_the_bytes() {
            for n in [1usize, 2, 3, 8, 199, 601] {
                let mut at = (300u16, 200u16);
                let mut pts = vec![at];
                for i in 1..n {
                    let (dx, dy) = super::WAYS[(i * i / 7) % 8];
                    at = (
                        at.0.wrapping_add_signed(dx as i16),
                        at.1.wrapping_add_signed(dy as i16),
                    );
                    pts.push(at);
                }
                let live = LiveStroke { id: 70_000, pts };
                let bytes = postcard::to_allocvec(&live).unwrap();
                assert!(bytes.len() <= 12 + n / 2, "{n}: {}", bytes.len());
                assert_eq!(postcard::from_bytes::<LiveStroke>(&bytes).unwrap(), live);
            }
        }

        /// Bytes from another player are never trusted.
        #[test]
        fn a_broken_stroke_is_refused() {
            let wire = |first: Option<(u16, u16)>, packed: Vec<u8>| {
                let bytes = postcard::to_allocvec(&(7u32, first, packed)).unwrap();
                postcard::from_bytes::<LiveStroke>(&bytes).is_ok()
            };
            assert!(wire(Some((5, 5)), vec![0x00, 0x80]));
            assert!(
                !wire(Some((5, 5)), vec![0x80, 0x00]),
                "a hole in the middle"
            );
            assert!(!wire(Some((5, 5)), vec![0x08]), "a hole at the front");
            assert!(!wire(Some((5, 5)), vec![0x90]), "no such way");
            assert!(!wire(Some((0, 5)), vec![0x44]), "off the left edge");
            assert!(!wire(None, vec![0x00]), "no start");
            assert!(!wire(Some((5, 5)), vec![0; 700]), "too long");
        }
    }
}

/// Normalises `(x, y)` to Q14 length; falls back to `(Q14, 0)` on zero.
#[inline]
fn norm_q14((x, y): (i32, i32)) -> (i16, i16) {
    let d2 = i64::from(x) * i64::from(x) + i64::from(y) * i64::from(y);
    let len = isqrt(d2 as u64) as i64;
    if len <= 0 {
        return (Q14 as i16, 0);
    }
    let ux = (i64::from(x) * i64::from(Q14) / len).clamp(i64::from(-Q14), i64::from(Q14)) as i16;
    let uy = (i64::from(y) * i64::from(Q14) / len).clamp(i64::from(-Q14), i64::from(Q14)) as i16;
    (ux, uy)
}

/// Clamps one waypoint to `[0..w, 0..h]` and then radially to `range` from `origin` (integer-only,
/// guaranteed Euclidean distance `<= range`, never panics).
#[inline]
pub(super) fn clamp_point(w: u16, h: u16, origin: Px, range: u16, pt: (u16, u16)) -> (u16, u16) {
    let max_x = i32::from(w.saturating_sub(1));
    let max_y = i32::from(h.saturating_sub(1));
    let mx = i32::from(pt.0).clamp(0, max_x);
    let my = i32::from(pt.1).clamp(0, max_y);
    let dx = i64::from(mx) - i64::from(origin.x);
    let dy = i64::from(my) - i64::from(origin.y);
    let r = i64::from(range);
    let d2 = dx * dx + dy * dy;
    if d2 <= r * r {
        return (mx as u16, my as u16);
    }
    // Ceiling integer sqrt ensures trunc(dx * r / d)^2 + trunc(dy * r / d)^2 <= r^2.
    let d_floor = isqrt(d2 as u64) as i64;
    let d = if d_floor * d_floor < d2 {
        d_floor + 1
    } else {
        d_floor
    }
    .max(1);
    let nx = (i64::from(origin.x) + dx * r / d).clamp(0, i64::from(max_x)) as u16;
    let ny = (i64::from(origin.y) + dy * r / d).clamp(0, i64::from(max_y)) as u16;
    (nx, ny)
}

/// Rotates a stroke's clamped waypoints about `origin` by `off` binary-angle units (positive
/// counter-clockwise in y-down screen coordinates, matching `spell::rotate`) for multi-copy
/// Paint modifiers (`twin_fork`, `triple_cast`, `starburst_ring`, §5.4).
pub(super) fn rotate_stroke(
    w: u16,
    h: u16,
    origin: Px,
    range: u16,
    stroke: &Stroke,
    off: i32,
) -> Stroke {
    if off == 0 || w == 0 || h == 0 {
        return *stroke;
    }
    let count = usize::from(stroke.n).min(STROKE_MAX_PTS);
    let a = u16::try_from(off.unsigned_abs()).unwrap_or(u16::MAX);
    let (c, s) = (
        i64::from(cos(a)),
        i64::from(sin(a)) * i64::from(off.signum()),
    );
    let q = i64::from(Q14);
    let max_x = i64::from(w.saturating_sub(1));
    let max_y = i64::from(h.saturating_sub(1));
    let mut pts = [(0u16, 0u16); STROKE_MAX_PTS];
    for (dst, &raw) in pts.iter_mut().zip(&stroke.pts[..count]) {
        let clamped = clamp_point(w, h, origin, range, raw);
        let dx = i64::from(clamped.0) - i64::from(origin.x);
        let dy = i64::from(clamped.1) - i64::from(origin.y);
        let rx = (dx * c + dy * s) / q;
        let ry = (-dx * s + dy * c) / q;
        let nx = (i64::from(origin.x) + rx).clamp(0, max_x) as u16;
        let ny = (i64::from(origin.y) + ry).clamp(0, max_y) as u16;
        *dst = (nx, ny);
    }
    Stroke {
        n: count as u8,
        pts,
    }
}

/// Pure, integer-only stroke planner (`terrain-flux-spec.md` §5.2):
/// 1. Clamps each waypoint to the `(w, h)` map.
/// 2. Clamps each waypoint radially to `range` px from `origin`.
/// 3. Walks each segment cell-by-cell (Bresenham), spending `2` half-pixels per cardinal step and
///    `3` per diagonal step, cutting the path as soon as `ink` (capped at [`STROKE_MAX_INK`]) runs
///    out.
///
/// Never panics on any input (INV-9). Shared by `Mode::Pen`, preview overlays, and ink gauges.
pub fn plan_stroke(
    w: u16,
    h: u16,
    origin: Px,
    range: u16,
    ink: u16,
    stroke: &Stroke,
) -> PlannedStroke {
    let ink_budget_half = u32::from(ink.min(STROKE_MAX_INK)) * 2;
    let count = usize::from(stroke.n).min(STROKE_MAX_PTS);
    if w == 0 || h == 0 || count == 0 {
        return PlannedStroke {
            ink_budget_half,
            end_dir: (Q14 as i16, 0),
            ..PlannedStroke::default()
        };
    }

    let mut clamped = [(0u16, 0u16); STROKE_MAX_PTS];
    for (dst, &raw) in clamped.iter_mut().zip(&stroke.pts[..count]) {
        *dst = clamp_point(w, h, origin, range, raw);
    }

    let p0 = clamped[0];
    let mut waypoints = Vec::with_capacity(count);
    waypoints.push(p0);
    let mut pixels = Vec::with_capacity(usize::from(ink.min(STROKE_MAX_INK)) + 1);
    pixels.push(p0);

    let mut ink_used_half = 0u32;
    let mut truncated = false;
    let mut last_seg = (0i32, 0i32);

    'outer: for &target in &clamped[1..count] {
        let Some(&start) = pixels.last() else {
            break;
        };
        let mut x = i32::from(start.0);
        let mut y = i32::from(start.1);
        let tx = i32::from(target.0);
        let ty = i32::from(target.1);
        if x == tx && y == ty {
            continue;
        }
        let dx = (tx - x).abs();
        let dy = (ty - y).abs();
        let sx = if x < tx { 1 } else { -1 };
        let sy = if y < ty { 1 } else { -1 };
        let mut err = dx - dy;
        let mut moved = false;

        while x != tx || y != ty {
            let prev_x = x;
            let prev_y = y;
            let e2 = err * 2;
            let mut step_x = false;
            let mut step_y = false;
            if e2 > -dy {
                err -= dy;
                x += sx;
                step_x = true;
            }
            if e2 < dx {
                err += dx;
                y += sy;
                step_y = true;
            }
            let cost = if step_x && step_y { 3u32 } else { 2u32 };
            if ink_used_half + cost > ink_budget_half {
                truncated = true;
                let end_pt = (prev_x as u16, prev_y as u16);
                if moved {
                    last_seg = (prev_x - i32::from(start.0), prev_y - i32::from(start.1));
                    if waypoints.last().copied() != Some(end_pt) {
                        waypoints.push(end_pt);
                    }
                }
                break 'outer;
            }
            ink_used_half += cost;
            pixels.push((x as u16, y as u16));
            moved = true;
        }

        if moved {
            last_seg = (tx - i32::from(start.0), ty - i32::from(start.1));
            if waypoints.last().copied() != Some(target) {
                waypoints.push(target);
            }
        }
    }

    let end_dir = if last_seg != (0, 0) {
        norm_q14(last_seg)
    } else {
        norm_q14((i32::from(p0.0) - origin.x, i32::from(p0.1) - origin.y))
    };

    PlannedStroke {
        waypoints,
        pixels,
        ink_used_half,
        ink_budget_half,
        truncated,
        end_dir,
    }
}

impl Sim {
    /// Plans a [`Stroke`] for `artificer`'s Paint `slot` (`0..=6`) using the exact reach
    /// (including `PhaseStep`) and ink (`CellsPct`, capped at [`STROKE_MAX_INK`]) the sim will
    /// execute (`terrain-flux-spec.md` §5.2). Pure: no state change, never panics.
    pub fn plan_stroke(
        &self,
        artificer: ArtificerId,
        slot: u8,
        stroke: &Stroke,
    ) -> Result<PlannedStroke, RejectReason> {
        self.plan_stroke_from(artificer, slot, stroke, None)
    }

    /// [`Sim::plan_stroke`] for a caster standing at `from` (see [`Sim::guide_warnings_from`]).
    pub fn plan_stroke_from(
        &self,
        artificer: ArtificerId,
        slot: u8,
        stroke: &Stroke,
        from: Option<Px>,
    ) -> Result<PlannedStroke, RejectReason> {
        let wi = self
            .artificer_index(artificer.0)
            .ok_or(RejectReason::BadTarget)?;
        if usize::from(slot) >= crate::SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if stroke.n == 0 || usize::from(stroke.n) > STROKE_MAX_PTS {
            return Err(RejectReason::BadTarget);
        }
        // A stroke is painted, so the caster's speed changes nothing.
        let w = self.posed(wi, from.map(|at| crate::Pose { at, vx: 0, vy: 0 }));
        let group = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        let (node, offset) = group.first().ok_or(RejectReason::BadSpell)?;
        if node.kind != DeliveryKind::Paint {
            return Err(RejectReason::BadSpell);
        }
        let eff_range = node.range.saturating_add(node.phase_step);
        let eff_ink = node.cells.min(STROKE_MAX_INK);
        let turned = rotate_stroke(
            self.state.w,
            self.state.h,
            w.centre(),
            eff_range,
            stroke,
            *offset,
        );
        Ok(plan_stroke(
            self.state.w,
            self.state.h,
            w.centre(),
            eff_range,
            eff_ink,
            &turned,
        ))
    }
}

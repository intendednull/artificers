//! Grid and wizard queries over a [`Sim`], mirroring the sim's own collision rules (solid and
//! powder cells block; off the grid is open). Read-only and integer-only.

use sim::tables::MatTags;
use sim::{MatId, Phase, Px, Sim, WIZARD_H, WIZARD_W, WizardView};

pub(crate) const W: i32 = WIZARD_W as i32;
pub(crate) const H: i32 = WIZARD_H as i32;

/// The material at `(x, y)`, or `None` off the grid.
pub fn mat_at(sim: &Sim, x: i32, y: i32) -> Option<MatId> {
    let (w, h) = sim.size();
    if x < 0 || y < 0 || x >= i32::from(w) || y >= i32::from(h) {
        return None;
    }
    let i = (y as usize) * usize::from(w) + x as usize; // in range: checked above
    sim.cells().get(i).map(|c| c.mat)
}

pub(crate) fn phase_of(sim: &Sim, m: MatId) -> Phase {
    sim.tables().mat(m).map_or(Phase::Solid, |p| p.phase)
}

/// Material name for agent-facing text.
pub fn mat_name(sim: &Sim, m: MatId) -> String {
    sim.tables()
        .mat(m)
        .map_or_else(|| format!("Mat{}", m.0), |p| p.name.clone())
}

/// Solid and powder cells block wizards and bodies (as `Sim::blocks`).
pub fn blocks(sim: &Sim, x: i32, y: i32) -> bool {
    mat_at(sim, x, y).is_some_and(|m| matches!(phase_of(sim, m), Phase::Solid | Phase::Powder))
}

/// A cell an agent should be warned about: hazard, explosive, or a damaging contact.
pub fn dangerous(sim: &Sim, m: MatId) -> bool {
    sim.tables().mat(m).is_some_and(|p| {
        p.tags.intersects(MatTags::HAZARD | MatTags::EXPLOSIVE) || p.contact_damage.is_some()
    })
}

/// Top-left pixel of a wizard's hitbox from its view (`pos` is the hitbox centre).
pub fn top_left(w: &WizardView) -> (i32, i32) {
    (w.pos.x - W / 2, w.pos.y - H / 2)
}

/// The feet row of a wizard (bottom row of its hitbox).
pub fn feet(w: &WizardView) -> Px {
    Px {
        x: w.pos.x,
        y: w.pos.y - H / 2 + H - 1,
    }
}

/// The hitbox at top-left `(px, py)` overlaps no blocking cell.
pub fn free(sim: &Sim, px: i32, py: i32) -> bool {
    (py..py + H).all(|y| (px..px + W).all(|x| !blocks(sim, x, y)))
}

/// The blocking material under a hitbox at `(px, py)` (as the sim's `support`).
pub fn support(sim: &Sim, px: i32, py: i32) -> Option<MatId> {
    let y = py + H;
    core::iter::once(px + W / 2)
        .chain(px..px + W)
        .find(|&x| blocks(sim, x, y))
        .and_then(|x| mat_at(sim, x, y))
}

/// Controllers never steer a wizard closer than this to the left or right map edge: past the
/// edge is a ring-out, and a hover hop over a border wall would carry it there.
pub const EDGE_MARGIN: i32 = 12;

/// Would a step in `dir` from top-left `px` enter the edge margin?
pub fn near_edge(sim: &Sim, px: i32, dir: i32) -> bool {
    let (w, _) = sim.size();
    if dir < 0 {
        px - 1 < EDGE_MARGIN
    } else if dir > 0 {
        px + W + 1 > i32::from(w) - EDGE_MARGIN
    } else {
        false
    }
}

/// Is it safe for a wizard with top-left `(px, py)` to move in `dir`? Unsafe when it would
/// enter the edge margin, the column just ahead drops more than `max_drop` px below its feet
/// (or into the abyss), or the first thing below is a dangerous material. A wall ahead is "safe"
/// (walking just stops). Also meaningful airborne: "is there footing ahead of me".
pub fn safe_ahead(sim: &Sim, px: i32, py: i32, dir: i32, max_drop: i32) -> bool {
    if near_edge(sim, px, dir) {
        return false;
    }
    let x = if dir > 0 { px + W + 1 } else { px - 2 };
    let feet = py + H - 1;
    // Wall or step: the sim handles it.
    if (feet - 3..=feet).any(|y| blocks(sim, x, y)) {
        return true;
    }
    for d in 1..=max_drop {
        let y = feet + d;
        match mat_at(sim, x, y) {
            None => return false,
            Some(m) if dangerous(sim, m) => return false,
            Some(m) if matches!(phase_of(sim, m), Phase::Solid | Phase::Powder) => return true,
            Some(_) => {}
        }
    }
    false
}

/// Pixels a grounded wizard could walk in `dir` before a wall it cannot step up, an unsafe drop
/// or `limit`. A kinematic approximation of the sim's walk (3 px auto-step, 3 px snap down).
pub fn walk_room(sim: &Sim, w: &WizardView, dir: i32, limit: i32) -> i32 {
    let (mut px, mut py) = top_left(w);
    let mut n = 0;
    while n < limit {
        if !safe_ahead(sim, px, py, dir, 24) {
            break;
        }
        if free(sim, px + dir, py) {
            px += dir;
        } else if let Some(k) =
            (1..=3).find(|&k| free(sim, px + dir, py - k) && free(sim, px, py - k))
        {
            px += dir;
            py -= k;
        } else {
            break;
        }
        if support(sim, px, py).is_none() {
            match (1..=3).find(|&k| support(sim, px, py + k).is_some() && free(sim, px, py + k)) {
                Some(k) => py += k,
                None => break,
            }
        }
        n += 1;
    }
    n
}

/// Integer distance.
pub fn dist(dx: i32, dy: i32) -> i32 {
    let d2 = i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy);
    i32::try_from(sim::trig::isqrt(d2.unsigned_abs())).unwrap_or(i32::MAX)
}

/// The first blocking cell on the line from `a` to `b` (exclusive of `a`), or `None` if clear.
pub fn line_of_sight(sim: &Sim, a: Px, b: Px) -> Option<(Px, MatId)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let n = dx.abs().max(dy.abs());
    for k in 1..=n {
        let (x, y) = (a.x + dx * k / n, a.y + dy * k / n);
        if blocks(sim, x, y) {
            return mat_at(sim, x, y).map(|m| (Px { x, y }, m));
        }
    }
    None
}

/// Where a wizard whose hitbox centre is `(x, y)` comes to stand: the centre `y` of the first
/// free hitbox at or below it with blocking footing under it. `None` over the abyss (or when
/// `(x, y)` is off the grid). A centre already standing (within 10 px above footing, the
/// arrival tolerance of `move_to`) maps to itself.
pub fn stand_below(sim: &Sim, x: i32, y: i32) -> Option<i32> {
    let (_, gh) = sim.size();
    let px = x - W / 2;
    let start = y - H / 2;
    if mat_at(sim, x, y).is_none() {
        return None;
    }
    let py = (start..i32::from(gh)).find(|&py| free(sim, px, py) && support(sim, px, py).is_some())?;
    let cy = py + H / 2;
    Some(if cy - y <= 10 { y } else { cy })
}

//! Grid and artificer queries over a [`Sim`], mirroring the sim's own collision rules (solid and
//! powder cells block; off the grid is open). Read-only and integer-only.

use sim::tables::MatTags;
use sim::{ARTIFICER_H, ARTIFICER_W, ArtificerView, MatId, Phase, Px, Sim};

pub(crate) const W: i32 = ARTIFICER_W as i32;
pub(crate) const H: i32 = ARTIFICER_H as i32;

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

/// Solid and powder cells block artificers and bodies (as `Sim::blocks`).
pub fn blocks(sim: &Sim, x: i32, y: i32) -> bool {
    mat_at(sim, x, y).is_some_and(|m| matches!(phase_of(sim, m), Phase::Solid | Phase::Powder))
}

/// A cell an agent should be warned about: hazard, explosive, or a damaging contact.
pub fn dangerous(sim: &Sim, m: MatId) -> bool {
    sim.tables().mat(m).is_some_and(|p| {
        p.tags.intersects(MatTags::HAZARD | MatTags::EXPLOSIVE) || p.contact_damage.is_some()
    })
}

/// Within this many px of the hitbox, hot terrain puts a artificer in danger (Neon, P3b).
pub const DANGER_PX: i32 = 8;

/// Why a artificer is in danger (Neon's P3b ruling on QA2 N4): the HUD's danger pip and the
/// observation's `danger` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Danger {
    /// Hot terrain within [`DANGER_PX`] of the hitbox (`px` = 0: touching it, or standing on
    /// it): a burning cell (`burning`, e.g. burning Wood) or a material that deals contact
    /// damage (Fire, Ember, Lava, Acid, Electricity).
    Hot { mat: MatId, burning: bool, px: i32 },
    /// At or below 25 % of max HP.
    LowHp,
}

/// Is `w` in danger, and why? Hot terrain wins over low HP (it says what to move away from).
/// `None` once knocked out (a artificer at 0 HP is still `alive` until the turn resolves: low HP).
pub fn danger(sim: &Sim, w: &ArtificerView) -> Option<Danger> {
    if !w.alive {
        return None;
    }
    hot_near(sim, w)
        .or_else(|| (u32::from(w.hp) * 4 <= u32::from(w.max_hp)).then_some(Danger::LowHp))
}

/// The nearest hot cell within [`DANGER_PX`] of `w`'s hitbox (Chebyshev distance; the feet row
/// counts as touching).
fn hot_near(sim: &Sim, w: &ArtificerView) -> Option<Danger> {
    let (px, py) = top_left(w);
    let (gw, _) = sim.size();
    let cells = sim.cells();
    let mut best: Option<Danger> = None;
    let mut best_d = i32::MAX;
    for y in py - DANGER_PX..py + H + 1 + DANGER_PX {
        for x in px - DANGER_PX..px + W + DANGER_PX {
            let Some(m) = mat_at(sim, x, y) else { continue };
            let i = (y as usize) * usize::from(gw) + x as usize; // on the grid: mat_at checked
            let burning = cells[i].flags.contains(sim::CellFlags::BURNING);
            let contact = sim
                .tables()
                .mat(m)
                .is_some_and(|p| p.contact_damage.is_some());
            if !(burning || contact) {
                continue;
            }
            let dx = (px - x).max(x - (px + W - 1)).max(0);
            let dy = (py - y).max(y - (py + H)).max(0);
            let d = dx.max(dy);
            if d < best_d {
                best_d = d;
                best = Some(Danger::Hot {
                    mat: m,
                    burning,
                    px: d,
                });
            }
        }
    }
    best
}

/// Top-left pixel of a artificer's hitbox from its view (`pos` is the hitbox centre).
pub fn top_left(w: &ArtificerView) -> (i32, i32) {
    (w.pos.x - W / 2, w.pos.y - H / 2)
}

/// The feet row of a artificer (bottom row of its hitbox).
pub fn feet(w: &ArtificerView) -> Px {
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

/// Shortest unobstructed walk out of the path of a nearby falling piece.
/// A rider is above the leading row. A player under a roof can stay put.
pub(crate) fn fall_exit(sim: &Sim, w: &ArtificerView) -> Option<(i32, u16)> {
    if !w.grounded {
        return None;
    }
    let (x, y) = top_left(w);
    let (lo, hi, bottom) = sim
        .falling_pieces()
        .map(|(a, b, c)| (i32::from(a), i32::from(b), i32::from(c)))
        .filter(|&(lo, hi, row)| lo < x + W && hi >= x && (1..=96).contains(&(y - row)))
        .max_by_key(|&(_, _, row)| row)?;
    if (bottom + 1..y).any(|row| blocks(sim, w.pos.x, row)) {
        return None;
    }
    let mut ways = [(-1, x + W - lo), (1, hi + 1 - x)];
    ways.sort_by_key(|&(_, n)| n);
    ways.into_iter()
        .find(|&(dir, n)| walk_room(sim, w, dir, n) == n)
        .map(|(dir, n)| (dir, n as u16))
}

/// Controllers never steer a artificer closer than this to the left or right map edge: past the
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

/// Is it safe for a artificer with top-left `(px, py)` to move in `dir`? Unsafe when it would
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

/// Pixels a grounded artificer could walk in `dir` before a wall it cannot step up, an unsafe drop
/// or `limit`. A kinematic approximation of the sim's walk (3 px auto-step, 3 px snap down).
pub fn walk_room(sim: &Sim, w: &ArtificerView, dir: i32, limit: i32) -> i32 {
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

/// A wall within 12 px in `dir` that is too tall to step up and low enough to jump, 4 to 34 px.
pub fn low_wall(sim: &Sim, w: &ArtificerView, dir: i32) -> bool {
    let (px, py) = top_left(w);
    (1..=12)
        .find(|n| (0..=3).all(|k| !free(sim, px + dir * n, py - k)))
        .is_some_and(|n| (4..=34).any(|k| free(sim, px + dir * n, py - k)))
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

/// Where a artificer whose hitbox centre is `(x, y)` comes to stand: the centre `y` of the first
/// free hitbox at or below it with blocking footing under it. `None` over the abyss (or when
/// `(x, y)` is off the grid). A centre already standing (within 10 px above footing, the
/// arrival tolerance of `move_to`) maps to itself.
pub fn stand_below(sim: &Sim, x: i32, y: i32) -> Option<i32> {
    let (_, gh) = sim.size();
    let px = x - W / 2;
    let start = y - H / 2;
    mat_at(sim, x, y)?;
    let py =
        (start..i32::from(gh)).find(|&py| free(sim, px, py) && support(sim, px, py).is_some())?;
    let cy = py + H / 2;
    Some(if cy - y <= 10 { y } else { cy })
}

/// How a `retreat {"to": [x, y]}` coordinate resolves against terrain (QA2 N8, QA3 R3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetreatSnap {
    /// Already open and within 10 px above footing: keep `[x, y]`.
    Keep,
    /// Open (mid-air) with footing more than 10 px below at `[x, sy]`.
    MidAir(i32),
    /// Inside solid/powder terrain; nearest standing surface above it is `[x, sy]`.
    BuriedAbove(i32),
    /// Inside solid/powder terrain with no surface above; nearest footing below is `[x, sy]`.
    BuriedBelow(i32),
    /// Open (mid-air) or off-grid with no footing below (the abyss).
    Abyss,
    /// Inside solid/powder terrain with no open footing anywhere in that column.
    Blocked,
}

/// Resolves a `retreat {"to": [x, y]}` target. If the hitbox at `[x, y]` overlaps solid/powder
/// terrain (e.g. a mound raised the floor), searches **up** to the surface first before falling
/// back downward (QA3 R3); if open (mid-air), projects down to the footing under it (QA2 N8).
pub fn snap_retreat_target(sim: &Sim, x: i32, y: i32) -> RetreatSnap {
    let (_, gh) = sim.size();
    let px = x - W / 2;
    let start = y - H / 2;
    if mat_at(sim, x, y).is_none() {
        return RetreatSnap::Abyss;
    }
    if !free(sim, px, start) {
        if let Some(py) = (0..start)
            .rev()
            .find(|&py| free(sim, px, py) && support(sim, px, py).is_some())
        {
            return RetreatSnap::BuriedAbove(py + H / 2);
        }
        if let Some(py) = (start + 1..i32::from(gh))
            .find(|&py| free(sim, px, py) && support(sim, px, py).is_some())
        {
            return RetreatSnap::BuriedBelow(py + H / 2);
        }
        return RetreatSnap::Blocked;
    }
    match (start..i32::from(gh)).find(|&py| free(sim, px, py) && support(sim, px, py).is_some()) {
        Some(py) => {
            let cy = py + H / 2;
            if cy - y <= 10 {
                RetreatSnap::Keep
            } else {
                RetreatSnap::MidAir(cy)
            }
        }
        None => RetreatSnap::Abyss,
    }
}

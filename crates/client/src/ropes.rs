//! The ropes that hold up a map's hanging pieces, drawn as pale twisted hemp with a few loose fibres.
//!
//! In the cells a rope is plain Wood: dark brown on a brown wall, between gold links that hold
//! against almost everything. So what can be cut was the part nobody saw. Drawing only, over the
//! world and under everything else: the cells, how they burn and how they break stay the simulation's.
//!
//! Hemp is a promise that cutting it brings something down. It comes from the supports the map
//! declares ([`sim::pieces`]), never from the look of the cells: loose wood, beams, posts, metal and
//! whatever a player builds keep their own look.

use bevy::prelude::*;
use sim::pieces::{Edge, Mask, Set, Support};
use sim::{Cell, CellFlags, MatId};

use crate::config::Config;
use crate::game::{GameSet, cell_to_world};
use crate::quad_batch::QuadBatch;
use crate::scene::{GameData, WorldSource};
use crate::world_render::CellFeed;

pub(crate) mod glint;
use glint::{AimedAt, Glint, Shown};

/// Over the world, under scorch marks, gas and Artificers.
const Z_ROPE: f32 = 1.0;
const Z_GLINT: f32 = 1.1;
/// Anything thicker is a beam or a branch.
const WIDEST: u16 = 3;
/// A shorter bit of wood between links is no rope.
const SHORTEST: usize = 3;
/// The turns of the twist, from light to dark.
const HEMP: [[u8; 3]; 3] = [[236, 218, 172], [205, 178, 122], [140, 108, 68]];
/// A rope with more free rows than this has a loose fibre every so many rows, a shorter one has two.
const FIBRE_ROWS: usize = 9;
const LONG: usize = 12;
/// Two on a rope with fewer than these look like a bow.
const TWO_FIBRES: usize = 7;
/// A cut this recent, in ticks, may be one that a restored world never had.
const UNSURE: u32 = 120;

/// One cell of rope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Strand {
    x: u16,
    y: u16,
    rgb: [u8; 3],
    /// The tick of the first look that found something else here. A rope does not grow back: wood
    /// put in its place is just wood.
    gone: Option<u32>,
}

/// Two cells beside the rope, drawn only where nothing else is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fibre {
    /// The strand it comes loose from.
    from: usize,
    cells: [(u16, u16); 2],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Ropes {
    strands: Vec<Strand>,
    fibres: Vec<Fibre>,
}

/// The rows of `support` that are rope, wholly of wood and in runs, from top to bottom.
fn rope_rows(support: &Support, body: &Mask, wood: MatId) -> Vec<u16> {
    let strip = &support.strip;
    if support.anchor != Edge::Top || !(1..=WIDEST).contains(&strip.w) {
        return Vec::new();
    }
    let w = usize::from(strip.w);
    let mut rows = Vec::new();
    let mut run = 0;
    let mut take = |y: u16, whole: bool| {
        if whole {
            rows.push(y);
            run += 1;
        } else {
            if run < SHORTEST {
                rows.truncate(rows.len() - run);
            }
            run = 0;
        }
        whole
    };
    for (y, row) in (strip.y..).zip(strip.cells.chunks_exact(w)) {
        take(y, row.iter().all(|&m| m == wood));
    }
    // The same rope often goes on into the piece, down to its knot.
    let mat = |x: u16, y: u16| body.at(x, y).map_or(MatId::AIR, |i| body.cells[i]);
    let columns = strip.x..strip.x + strip.w;
    let mut goes_on = strip.cells.ends_with(&vec![wood; w]);
    for y in strip.y + strip.h..body.y + body.h {
        goes_on = goes_on
            && columns.clone().all(|x| mat(x, y) == wood)
            && mat(strip.x.wrapping_sub(1), y) == MatId::AIR
            && mat(columns.end, y) == MatId::AIR;
        if !take(y, goes_on) {
            break;
        }
    }
    take(0, false);
    rows
}

impl Ropes {
    fn of(set: &Set, wood: MatId) -> Ropes {
        let mut all = Ropes::default();
        for piece in &set.pieces {
            for support in &piece.supports {
                all.hang(support, &rope_rows(support, &piece.body, wood));
            }
        }
        all
    }

    fn hang(&mut self, support: &Support, rows: &[u16]) {
        let (left, w) = (support.strip.x, support.strip.w);
        let first = self.strands.len();
        for &y in rows {
            self.strands.extend((0..w).map(|i| Strand {
                x: left + i,
                y,
                rgb: HEMP[usize::from(i + y) % HEMP.len()],
                gone: None,
            }));
        }
        // Never beside a link or a knot.
        let inner: Vec<usize> = (1..rows.len().saturating_sub(1))
            .filter(|&i| rows[i - 1] + 1 == rows[i] && rows[i] + 1 == rows[i + 1])
            .collect();
        let at: Vec<usize> = if inner.len() > LONG {
            let skip = inner.len() % 3;
            inner.into_iter().skip(skip).step_by(FIBRE_ROWS).collect()
        } else if inner.len() < TWO_FIBRES {
            inner.get(inner.len() / 2).into_iter().copied().collect()
        } else {
            inner
                .last()
                .into_iter()
                .chain(inner.first())
                .copied()
                .collect()
        };
        for (n, i) in at.into_iter().enumerate() {
            let y = rows[i];
            let row = first + i * usize::from(w);
            let (from, near, far) = if n % 2 == 0 {
                (row + usize::from(w) - 1, left + w, left + w + 1)
            } else {
                (row, left.wrapping_sub(1), left.wrapping_sub(2))
            };
            self.fibres.push(Fibre {
                from,
                cells: [(near, y), (far, y + 1)],
            });
        }
    }

    /// After the world was replaced by a corrected or another one at `tick`.
    fn restored(&mut self, tick: u32) {
        for s in &mut self.strands {
            s.gone = s.gone.filter(|&g| g.saturating_add(UNSURE) <= tick);
        }
    }

    /// What to draw now: cells with their colour and alpha.
    fn look(
        &mut self,
        cells: &[Cell],
        (w, h): (u16, u16),
        wood: MatId,
        tick: u32,
        out: &mut Vec<(u16, u16, [u8; 4])>,
    ) {
        out.clear();
        let cell = |x: u16, y: u16| {
            (x < w && y < h)
                .then(|| cells.get(usize::from(y) * usize::from(w) + usize::from(x)))
                .flatten()
        };
        let mut shown = vec![false; self.strands.len()];
        for (s, shown) in self.strands.iter_mut().zip(&mut shown) {
            // Before the cut: a replay went back, or the practice room was reset.
            s.gone = s.gone.filter(|&g| g <= tick);
            let here = cell(s.x, s.y).filter(|c| c.mat == wood);
            if here.is_none() {
                s.gone.get_or_insert(tick);
            }
            // While it burns or carries a charge the world shows that, on the dark wood.
            *shown = s.gone.is_none()
                && here
                    .is_some_and(|c| !c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED));
            if *shown {
                let [r, g, b] = s.rgb;
                out.push((s.x, s.y, [r, g, b, 255]));
            }
        }
        for f in self.fibres.iter().filter(|f| shown[f.from]) {
            for ((x, y), alpha) in f.cells.into_iter().zip([255, 191]) {
                if cell(x, y).is_none_or(|c| c.mat != MatId::AIR) {
                    break;
                }
                let [r, g, b] = HEMP[1];
                out.push((x, y, [r, g, b, alpha]));
            }
        }
    }
}

#[derive(Resource)]
struct RopeLayer {
    batch: QuadBatch,
    wood: MatId,
    /// The match and the map that `ropes` is for.
    of: Option<(u64, sim::BlobHash)>,
    ropes: Ropes,
    /// [`WorldSource::restores`] at the last look.
    restores: u32,
    shown: Vec<(u16, u16, [u8; 4])>,
    next: Vec<(u16, u16, [u8; 4])>,
    metal: MatId,
    glint: Glint,
    light: QuadBatch,
    lit: Vec<(u16, u16, [u8; 4])>,
}

pub struct RopePlugin;

impl Plugin for RopePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AimedAt>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    draw.after(GameSet::Tick).before(GameSet::Sprites),
                    // After the guide of this frame: the last one's may belong to another match.
                    light.after(GameSet::Sprites),
                ),
            );
    }
}

fn setup(
    mut commands: Commands,
    data: Res<GameData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<ColorMaterial>>,
) {
    let batch = QuadBatch::spawn(&mut commands, &mut meshes, &mut mats, None, Z_ROPE);
    let light = QuadBatch::spawn(&mut commands, &mut meshes, &mut mats, None, Z_GLINT);
    commands.insert_resource(RopeLayer {
        batch,
        wood: data.mat("Wood"),
        of: None,
        ropes: Ropes::default(),
        restores: 0,
        shown: Vec::new(),
        next: Vec::new(),
        metal: data.mat("Metal"),
        glint: Glint::default(),
        light,
        lit: Vec::new(),
    });
}

fn draw(
    data: Res<GameData>,
    source: Res<WorldSource>,
    feed: Res<CellFeed>,
    mut layer: ResMut<RopeLayer>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let l = &mut *layer;
    let of = source
        .piece_set()
        .map(|key| (source.match_generation(), key));
    if l.of != of {
        l.of = of;
        l.glint.clear();
        l.restores = source.restores();
        l.ropes = of
            .and_then(|(_, key)| data.tables.piece_sets.iter().find(|s| s.level == key))
            .map_or_else(Ropes::default, |set| Ropes::of(set, l.wood));
    }
    // The picture of the world holds still for a moment after a hard hit.
    if feed.hold || l.ropes.strands.is_empty() && l.shown.is_empty() {
        return;
    }
    let (size, tick) = (source.size(), source.tick());
    if l.restores != source.restores() {
        l.restores = source.restores();
        l.ropes.restored(tick);
    }
    l.ropes
        .look(source.cells(), size, l.wood, tick, &mut l.next);
    if l.next == l.shown {
        return;
    }
    std::mem::swap(&mut l.next, &mut l.shown);
    paint(&mut l.batch, &l.shown, size, &mut meshes);
}

fn light(
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    data: Res<GameData>,
    source: Res<WorldSource>,
    aim: Res<AimedAt>,
    mut layer: ResMut<RopeLayer>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let l = &mut *layer;
    let key = l.of.map(|(_, key)| key);
    let Some(set) = key.and_then(|k| data.tables.piece_sets.iter().find(|s| s.level == k)) else {
        if !l.lit.is_empty() {
            l.lit.clear();
            paint(&mut l.light, &l.lit, source.size(), &mut meshes);
        }
        return;
    };
    let shown = Shown {
        cells: source.cells(),
        size: source.size(),
        metal: l.metal,
    };
    let was_dark = l.lit.is_empty();
    let dt = time.delta_secs().min(0.05);
    let calm = cfg.fx.reduced_flash;
    l.glint.step(set, shown, &aim, dt, calm, &mut l.lit);
    if !(was_dark && l.lit.is_empty()) {
        paint(&mut l.light, &l.lit, source.size(), &mut meshes);
    }
}

/// Shows these cells and no others.
fn paint(
    batch: &mut QuadBatch,
    cells: &[(u16, u16, [u8; 4])],
    size: (u16, u16),
    meshes: &mut Assets<Mesh>,
) {
    batch.clear();
    for &(x, y, rgba) in cells {
        let middle = Vec2::new(f32::from(x) + 0.5, f32::from(y) + 0.5);
        batch.push_rgba(cell_to_world(middle, size), Vec2::ONE, rgba);
    }
    batch.commit(meshes);
}

#[cfg(test)]
mod tests;

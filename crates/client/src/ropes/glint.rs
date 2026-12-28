//! The answer of a hanging piece to the player's own aim.
//!
//! When the aim guide touches something soft that holds a piece up, light runs along that support
//! once, and a thin pale line shows the piece while the aim stays. It tells what hangs there, not
//! whether the spell in hand is strong enough, so nothing of it looks like a target. Only the person
//! who aims has a guide, so nobody else sees it.

use sim::pieces::{Edge, Mask, Piece, Set, Support};
use sim::{Cell, MatId, Px};

/// Where the player's own guide lies this frame, in cells. Empty without one.
#[derive(bevy::prelude::Resource, Default)]
pub(crate) struct AimedAt {
    /// Where the shot first stops in the ground, if it does.
    pub stop: Option<Px>,
    /// The route of a ray, which goes through what it cuts.
    pub ray: Vec<Px>,
    pub(super) hand: Hand,
}

/// Whether the player has done anything with the aim in this turn.
#[derive(Default)]
pub(super) struct Hand {
    /// The match, the turn and whose it is.
    turn: Option<(u64, u32, Option<sim::ArtificerId>)>,
    cursor: Option<bevy::math::Vec2>,
    aim: u16,
    used: bool,
}

impl AimedAt {
    pub(crate) fn clear(&mut self) {
        self.stop = None;
        self.ray.clear();
    }

    /// Call it in every frame. True once the aim was moved or pulled in this `turn`. A turn often
    /// begins with an aim that rests on a rope by chance, and with a camera that moves the world
    /// under a still mouse; neither is the player's doing.
    pub(crate) fn in_use(
        &mut self,
        turn: Option<(u64, u32, Option<sim::ArtificerId>)>,
        cursor: Option<bevy::math::Vec2>,
        aim: u16,
        pulls: bool,
    ) -> bool {
        let h = &mut self.hand;
        if h.turn != turn {
            h.used = false;
        } else if h.cursor != cursor && h.aim != aim {
            // Over a button the mouse moves and the aim does not.
            h.used = true;
        }
        h.used |= pulls;
        (h.turn, h.cursor, h.aim) = (turn, cursor, aim);
        h.used
    }
}

/// Seconds the light takes along the support.
const RUN: f32 = 0.4;
/// Seconds in which the line round the piece comes and goes.
const FADE: f32 = 0.2;
/// The aim must have been elsewhere for so long before the light runs again.
const REST: f32 = 0.6;
/// Half the length of the light, in cells.
const LIGHT: f32 = 7.0;
/// A shot stops with its middle this far from what it hits, at most.
const REACH: i32 = 3;
const PALE: [u8; 3] = [255, 244, 205];
const LINE_ALPHA: f32 = 0.5;
const LIGHT_ALPHA: f32 = 0.7;

/// The world shown, for asking what is where.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    pub cells: &'a [Cell],
    pub size: (u16, u16),
    /// Holds against almost everything.
    pub metal: MatId,
}

impl Shown<'_> {
    fn mat(&self, x: u16, y: u16) -> Option<MatId> {
        let (w, h) = self.size;
        (x < w && y < h)
            .then(|| {
                self.cells
                    .get(usize::from(y) * usize::from(w) + usize::from(x))
            })
            .flatten()
            .map(|c| c.mat)
    }

    /// Whether most of the piece's frame is still where the map put it.
    fn hangs(&self, p: &Piece) -> bool {
        let (mut all, mut here) = (0, 0);
        for (i, _) in p.frame.iter().enumerate().filter(|(_, f)| **f) {
            let (x, y) = p.body.position(i);
            all += 1;
            here += usize::from(self.mat(x, y) == Some(p.body.cells[i]));
        }
        here * 2 > all
    }

    /// The cells of a support that a spell can get through and that are still there.
    fn soft(&self, p: &Piece, support: usize) -> impl Iterator<Item = (u16, u16)> {
        let s = &p.supports[support];
        (0..s.strip.cells.len())
            .filter(move |&i| self.softens(s, i))
            .map(move |i| s.strip.position(i))
    }

    /// Whether cell `i` of the support is still there and a cut through it can part the support.
    /// Beside metal it can't.
    fn softens(&self, s: &Support, i: usize) -> bool {
        let m = &s.strip;
        if !self.stands(m, i) {
            return false;
        }
        let (w, at) = (usize::from(m.w), i % usize::from(m.w));
        match s.anchor {
            Edge::Top | Edge::Bottom => !m.cells[i - at..][..w].contains(&self.metal),
            Edge::Left | Edge::Right => {
                !(m.cells[at..].iter().step_by(w)).any(|c| *c == self.metal)
            }
        }
    }

    /// Whether cell `i` of the map's `m` is still what it was.
    fn stands(&self, m: &Mask, i: usize) -> bool {
        let (x, y) = m.position(i);
        m.cells[i] != MatId::AIR && self.mat(x, y) == Some(m.cells[i])
    }

    /// Whether the support still joins the piece to its fixed end. What is left of one that was cut
    /// holds nothing, though the piece may hang on by another.
    fn carries(&self, p: &Piece, support: usize) -> bool {
        let Support {
            strip,
            anchor,
            joints,
        } = &p.supports[support];
        let mut seen = vec![false; strip.cells.len()];
        let mut todo: Vec<usize> = (0..strip.cells.len())
            .filter(|&i| strip.on_edge(i, *anchor))
            .collect();
        while let Some(i) = todo.pop() {
            if !std::mem::replace(&mut seen[i], true) && self.stands(strip, i) {
                if (joints.iter())
                    .any(|&(s, b)| usize::from(s) == i && self.stands(&p.body, usize::from(b)))
                {
                    return true;
                }
                todo.extend(strip.neighbours(i).filter_map(|(x, y)| strip.at(x, y)));
            }
        }
        false
    }

    /// The piece and support that the aim meets, the nearest one first.
    fn touched(&self, set: &Set, aim: &AimedAt) -> Option<(usize, usize)> {
        let supports = || {
            (set.pieces.iter().enumerate())
                .flat_map(|(i, p)| (0..p.supports.len()).map(move |s| (i, p, s)))
        };
        // Hundreds of points in every frame: ask the few strips, not all their cells.
        let through = || {
            aim.ray.iter().find_map(|a| {
                let (x, y) = (u16::try_from(a.x).ok()?, u16::try_from(a.y).ok()?);
                supports().find_map(|(i, p, s)| {
                    let support = &p.supports[s];
                    let cell = support.strip.at(x, y)?;
                    self.softens(support, cell).then_some((i, s))
                })
            })
        };
        let stopped = || {
            let a = aim.stop?;
            supports()
                .flat_map(|(i, p, s)| self.soft(p, s).map(move |c| (c, (i, s))))
                .filter_map(|((x, y), at)| {
                    let (dx, dy) = (a.x - i32::from(x), a.y - i32::from(y));
                    let near = dx.abs() <= REACH && dy.abs() <= REACH;
                    near.then_some((dx * dx + dy * dy, at))
                })
                .min()
                .map(|(_, at)| at)
        };
        through()
            .or_else(stopped)
            .filter(|&(i, s)| self.hangs(&set.pieces[i]) && self.carries(&set.pieces[i], s))
    }
}

/// What is lit, and since when.
#[derive(Default)]
pub(super) struct Glint {
    /// Piece and support.
    at: Option<(usize, usize)>,
    /// Seconds since the light began.
    age: f32,
    /// Seconds since the aim left.
    away: f32,
    /// How much of the line is there.
    line: f32,
    /// The cells of the piece that are left, in the order of its mask, and those round them.
    left: Vec<bool>,
    round: Vec<(u16, u16)>,
}

impl Glint {
    pub fn step(
        &mut self,
        set: &Set,
        shown: Shown<'_>,
        aim: &AimedAt,
        dt: f32,
        calm: bool,
        out: &mut Vec<(u16, u16, [u8; 4])>,
    ) {
        out.clear();
        let touched = shown.touched(set, aim);
        match touched {
            Some(at) => {
                if self.at != Some(at) {
                    *self = Glint {
                        at: Some(at),
                        ..Glint::default()
                    };
                } else if self.away >= REST {
                    self.age = 0.0;
                }
                self.away = 0.0;
                self.line = (self.line + dt / FADE).min(1.0);
            }
            None => {
                self.away += dt;
                self.line = (self.line - dt / FADE).max(0.0);
            }
        }
        let Some((i, s)) = self.at else { return };
        if self.line == 0.0 && self.age >= RUN {
            return;
        }
        let Some(p) = set.pieces.get(i).filter(|p| shown.hangs(p)) else {
            *self = Glint::default();
            return;
        };
        let part = |alpha: f32| {
            let [r, g, b] = PALE;
            [r, g, b, (alpha * 255.0).round() as u8]
        };
        if self.line > 0.0 {
            // It can lose parts, or its contents, while the aim is on it.
            let left = p.body.cells.len();
            let same = self.left.len() == left
                && (self.left.iter().enumerate()).all(|(i, &was)| was == shown.stands(&p.body, i));
            if !same {
                self.left = (0..left).map(|i| shown.stands(&p.body, i)).collect();
                self.round = outline(&p.body, &self.left);
            }
            let ink = part(LINE_ALPHA * self.line);
            let free = |&&(x, y): &&(u16, u16)| shown.mat(x, y) == Some(MatId::AIR);
            out.extend(self.round.iter().filter(free).map(|&(x, y)| (x, y, ink)));
        }
        // Once begun, the light runs to its end.
        if self.age < RUN && !calm {
            let support = &p.supports[s];
            let m = &support.strip;
            let long = f32::from(match support.anchor {
                Edge::Top | Edge::Bottom => m.h,
                Edge::Left | Edge::Right => m.w,
            });
            let middle = self.age / RUN * (long + 2.0 * LIGHT) - LIGHT;
            for (x, y) in shown.soft(p, s) {
                let along = f32::from(match support.anchor {
                    Edge::Top => y - m.y,
                    Edge::Bottom => m.y + m.h - 1 - y,
                    Edge::Left => x - m.x,
                    Edge::Right => m.x + m.w - 1 - x,
                });
                let k = 1.0 - (along - middle).abs() / LIGHT;
                if k > 0.0 {
                    out.push((x, y, part(LIGHT_ALPHA * k)));
                }
            }
        }
        self.age += dt;
    }

    pub fn clear(&mut self) {
        *self = Glint::default();
    }
}

/// The cells beside those that are `left` of a piece, each once.
fn outline(m: &Mask, left: &[bool]) -> Vec<(u16, u16)> {
    let own = |x: u16, y: u16| m.at(x, y).is_some_and(|i| left[i]);
    let mut round: Vec<(u16, u16)> = (0..left.len())
        .filter(|&i| left[i])
        .flat_map(|i| m.neighbours(i))
        .filter(|&(x, y)| !own(x, y))
        .collect();
    round.sort_unstable();
    round.dedup();
    round
}

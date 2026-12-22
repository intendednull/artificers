//! An infused Liquid pours ordinary Water with its Element at the core, so the
//! cells alone cannot say what was cast. Dye the stream on the client, let the
//! color run with the water, then fade it. Never read by the simulation.
use super::{Rect, Rgba, Tables};
use sim::{
    Cell, MatId, Phase,
    view::{BodyAdornments, EmitterHead},
};

/// Full strength while the stream falls, then a fade as it settles into a pool.
const LIFE: u32 = 150;
const FADE: u32 = 60;
const MAX_CELLS: usize = 3000;
/// Cells one frame may look at while drops search for their water. Past it, a
/// drop that lost its cell gives up its color. Only a large pour that drains
/// or gets buried all at once comes near.
const MAX_LOOKS: usize = 100_000;

#[derive(Clone, Copy)]
struct Drop {
    at: usize,
    element: MatId,
    age: u32,
}

#[derive(Default)]
pub struct Dye {
    drops: Vec<Drop>,
    /// One flag per world cell, so two drops never share one.
    wet: Vec<bool>,
    ticks: u32,
}

impl Dye {
    pub fn clear(&mut self) {
        self.drops.clear();
        self.wet.clear();
    }

    /// Follow the cells through `ticks` of flow, then soak each live jet.
    pub fn step(
        &mut self,
        cells: &[Cell],
        (w, h): (u16, u16),
        tables: &Tables,
        ticks: u32,
        jets: impl Iterator<Item = BodyAdornments>,
    ) {
        let width = usize::from(w);
        if cells.len() != width * usize::from(h) || width == 0 {
            return self.clear();
        }
        self.ticks = self.ticks.wrapping_add(ticks);
        if self.wet.len() != cells.len() {
            self.drops.clear();
            self.wet.clear();
            self.wet.resize(cells.len(), false);
        }
        let liquid = |i: usize, element: MatId| {
            let mat = cells[i].mat;
            mat != element && tables.mat(mat).is_some_and(|m| m.phase == Phase::Liquid)
        };
        if ticks > 0 && !self.drops.is_empty() {
            // Lowest first: the front of a falling stream makes room for the rest.
            self.drops.sort_unstable_by_key(|d| std::cmp::Reverse(d.at));
            let wet = &mut self.wet;
            let near = near(ticks);
            let mut looks = MAX_LOOKS;
            self.drops.retain_mut(|d| {
                wet[d.at] = false;
                d.age += ticks;
                if d.age >= LIFE {
                    return false;
                }
                let Some(at) = flow(d.at, width, cells.len(), &near, &mut looks, |i| {
                    liquid(i, d.element).then(|| wet[i])
                }) else {
                    return false;
                };
                d.at = at;
                wet[at] = true;
                true
            });
        }
        for jet in jets {
            if jet.emitter != EmitterHead::Liquid {
                continue;
            }
            let Some(element) = jet.material else {
                continue;
            };
            let (dx, dy) = (jet.at.x - jet.origin.x, jet.at.y - jet.origin.y);
            let steps = dx.abs().max(dy.abs()).max(1);
            let r = i32::from(jet.width / 2) + 1;
            for k in 0..=steps {
                let (cx, cy) = (jet.origin.x + dx * k / steps, jet.origin.y + dy * k / steps);
                // A steep jet is widest across, a level one is widest down.
                for lane in -r..=r {
                    let (x, y) = if dx.abs() >= dy.abs() {
                        (cx, cy + lane)
                    } else {
                        (cx + lane, cy)
                    };
                    if !(0..i32::from(w)).contains(&x) || !(0..i32::from(h)).contains(&y) {
                        continue;
                    }
                    let at = y as usize * width + x as usize;
                    if !self.wet[at] && self.drops.len() < MAX_CELLS && liquid(at, element) {
                        self.wet[at] = true;
                        self.drops.push(Drop {
                            at,
                            element,
                            age: 0,
                        });
                    }
                }
            }
        }
    }

    /// Runs of equal color on a row share one rectangle.
    pub fn draw(&self, w: u16, tables: &Tables, reduced: bool, rect: &mut Rect<'_>) {
        let width = usize::from(w);
        if width == 0 || self.drops.is_empty() {
            return;
        }
        let clock = if reduced { 0 } else { (self.ticks / 4) as i32 };
        let mut pixels: Vec<(usize, Rgba)> = self
            .drops
            .iter()
            .filter_map(|d| {
                let name = &tables.mat(d.element)?.name;
                let (x, y) = ((d.at % width) as i32, (d.at / width) as i32);
                let [r, g, b, a] = ink(name, x, y, clock);
                let left = (LIFE - d.age).min(FADE) * u32::from(a) / FADE;
                // Few alpha steps, so a fading run still merges.
                Some((d.at, [r, g, b, (left / 16 * 16) as u8]))
            })
            .collect();
        pixels.sort_unstable_by_key(|p| p.0);
        let mut i = 0;
        while i < pixels.len() {
            let (at, color) = pixels[i];
            let mut n = 1;
            while i + n < pixels.len()
                && pixels[i + n] == (at + n, color)
                && !(at + n).is_multiple_of(width)
            {
                n += 1;
            }
            if color[3] > 0 {
                rect((at % width) as i32, (at / width) as i32, n as i32, 1, color);
            }
            i += n;
        }
    }
}

/// The cells a drop can reach in `ticks`, nearest first. Down costs less than
/// sideways.
fn near(ticks: u32) -> Vec<(i32, i32)> {
    let reach = ticks.saturating_mul(2).saturating_add(2).min(12) as i32;
    let mut near: Vec<_> = (-1..=reach)
        .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
        .collect();
    near.sort_by_key(|(dx, dy)| dx.abs() * 2 + dy.abs());
    near
}

/// Where a drop at `from` went: itself while still liquid, otherwise the
/// nearest free liquid cell below or beside it. Then run to the open front, so
/// the color reaches the foot of a stream whose upper cells keep refilling.
fn flow(
    from: usize,
    width: usize,
    len: usize,
    near: &[(i32, i32)],
    looks: &mut usize,
    state: impl Fn(usize) -> Option<bool>,
) -> Option<usize> {
    if state(from) == Some(false) {
        return Some(from);
    }
    let (x, y) = ((from % width) as i32, (from / width) as i32);
    for &(dx, dy) in near {
        *looks = looks.checked_sub(1)?;
        let (nx, ny) = (x + dx, y + dy);
        if nx < 0 || ny < 0 || nx >= width as i32 {
            continue;
        }
        let at = ny as usize * width + nx as usize;
        if at < len && state(at) == Some(false) {
            return Some(at);
        }
    }
    None
}

/// Color and a texture that reads without it: facets, flakes, bolts, flames
/// and grains. Coordinates are world cells, so the texture stays put.
fn ink(name: &str, x: i32, y: i32, clock: i32) -> Rgba {
    let grain = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).rem_euclid(11);
    match name {
        // Clear cyan with slanted white facets.
        "Ice" => match (x + 2 * y).rem_euclid(7) {
            0 | 1 => [244, 254, 255, 240],
            _ => [104, 222, 250, 215],
        },
        // White clumps in lilac slush.
        "Snow" => {
            if (x.div_euclid(2) + y.div_euclid(2)).rem_euclid(2) == 0 {
                [255, 255, 255, 245]
            } else {
                [186, 190, 226, 230]
            }
        }
        "Electricity" => {
            let zig = ((x + clock * 3).rem_euclid(8) - 4).abs();
            match (y + zig).rem_euclid(6) {
                0 => [255, 255, 214, 250],
                1 => [125, 242, 255, 235],
                _ => [38, 104, 232, 205],
            }
        }
        // Tongues that climb through the stream.
        "Fire" => match (y + clock + (x.rem_euclid(5) - 2).abs() * 2).rem_euclid(7) {
            0 | 1 => [255, 232, 116, 245],
            2 | 3 => [255, 140, 36, 235],
            _ => [214, 62, 20, 215],
        },
        "Gunpowder" => match grain {
            0 | 1 => [255, 176, 74, 250],
            2..=5 => [122, 108, 116, 240],
            _ => [72, 62, 72, 235],
        },
        "Brimstone" => match grain {
            0..=2 => [255, 250, 190, 245],
            _ => [226, 198, 44, 230],
        },
        _ => {
            let c = crate::elements::material_colors(name);
            let [r, g, b] = if grain < 3 { c.core } else { c.tip };
            [r, g, b, 215]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u16 = 40;
    const H: u16 = 30;

    fn world(water: &[usize]) -> Vec<Cell> {
        let tables = tables();
        let id = tables
            .materials
            .iter()
            .position(|m| m.name == "Water")
            .unwrap();
        let mut cells = vec![Cell::AIR; usize::from(W) * usize::from(H)];
        for &i in water {
            cells[i].mat = MatId(id as u8);
        }
        cells
    }

    fn tables() -> std::sync::Arc<Tables> {
        crate::scene::GameData::load().unwrap().tables.clone()
    }

    fn jet(element: &str) -> BodyAdornments {
        let data = crate::scene::GameData::load().unwrap();
        BodyAdornments {
            emitter: EmitterHead::Liquid,
            origin: sim::Px { x: 5, y: 5 },
            at: sim::Px { x: 20, y: 5 },
            width: 2,
            material: Some(data.mat(element)),
            ..Default::default()
        }
    }

    fn paint(dye: &Dye, tables: &Tables) -> Vec<(i32, i32, i32, i32, Rgba)> {
        let mut out = Vec::new();
        dye.draw(W, tables, true, &mut |x, y, w, h, c| {
            out.push((x, y, w, h, c))
        });
        out
    }

    #[test]
    fn dye_marks_only_water_follows_it_down_and_fades() {
        let t = tables();
        let row = |y: usize| (8..16).map(|x| y * 40 + x).collect::<Vec<_>>();
        let mut dye = Dye::default();
        dye.step(&world(&row(5)), (W, H), &t, 1, [jet("Ice")].into_iter());
        assert_eq!(paint(&dye, &t).iter().map(|r| r.2).sum::<i32>(), 8);
        for y in 6..12 {
            dye.step(&world(&row(y)), (W, H), &t, 1, [].into_iter());
            let marks = paint(&dye, &t);
            assert_eq!(marks.iter().map(|r| r.2).sum::<i32>(), 8);
            assert!(marks.iter().all(|r| r.1 == y as i32));
        }
        dye.step(&world(&row(11)), (W, H), &t, LIFE, [].into_iter());
        assert!(paint(&dye, &t).is_empty());
        // An untouched lake elsewhere, and a dried-up stream, stay plain.
        dye.step(&world(&row(20)), (W, H), &t, 1, [jet("Ice")].into_iter());
        assert!(paint(&dye, &t).is_empty());
    }

    #[test]
    fn a_large_pour_that_vanishes_at_once_searches_a_bounded_number_of_cells() {
        let mut looks = MAX_LOOKS;
        let near = near(4);
        let mut asked = 0;
        for _ in 0..MAX_CELLS {
            let count = std::cell::Cell::new(0);
            let at = flow(600, usize::from(W), 1200, &near, &mut looks, |_| {
                count.set(count.get() + 1);
                None
            });
            assert_eq!(at, None);
            asked += count.get();
        }
        assert!(asked <= MAX_LOOKS + MAX_CELLS);
        // Nearest first, and straight down before sideways.
        let mut looks = MAX_LOOKS;
        let wet = [701, 661, 659];
        let at = flow(620, usize::from(W), 1200, &near, &mut looks, |i| {
            wet.contains(&i).then_some(false)
        });
        assert_eq!(at, Some(659));
    }

    #[test]
    fn every_element_dyes_the_same_stream_differently_even_without_color() {
        let t = tables();
        let cells = world(&(0..15).flat_map(|x| [205 + x, 165 + x]).collect::<Vec<_>>());
        let mut colors = std::collections::BTreeSet::new();
        let mut shades = std::collections::BTreeSet::new();
        for name in [
            "Fire",
            "Ice",
            "Snow",
            "Electricity",
            "Gunpowder",
            "Brimstone",
        ] {
            let mut dye = Dye::default();
            dye.step(&cells, (W, H), &t, 1, [jet(name)].into_iter());
            let marks = paint(&dye, &t);
            assert!(marks.len() > 4, "{name}");
            let light =
                |[r, g, b, _]: Rgba| (u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 250;
            assert!(colors.insert(marks.clone()), "{name}");
            assert!(
                shades.insert(
                    marks
                        .iter()
                        .map(|m| (m.0, m.1, light(m.4)))
                        .collect::<Vec<_>>()
                ),
                "{name}"
            );
        }
    }
}

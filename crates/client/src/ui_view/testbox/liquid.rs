//! Small CPU equivalent of the arena's liquid_light shader. Sample only the
//! actual liquid cell and its neighbours, so a moving drop never acquires
//! invisible extra reach in the practice cavern.

use super::{W, blend};
use crate::palette::top;
use sim::{Cell, MatId};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Liquid {
    tones: [[u8; 4]; 3],
    style: u8,
}

pub(crate) fn ramps(set: &content::schema::ContentSet) -> Vec<Option<Liquid>> {
    set.materials
        .iter()
        .map(|m| {
            if m.phase != sim::Phase::Liquid {
                return None;
            }
            let palette = &m.render.palette;
            let tones = std::array::from_fn(|i| {
                let [r, g, b] = palette
                    .get(i)
                    .or_else(|| palette.last())
                    .map_or([0, 0, 0], |s| crate::palette::hex(s));
                [r, g, b, 255]
            });
            Some(Liquid {
                tones,
                style: crate::palette::top_code(m.render.anim.as_ref()),
            })
        })
        .collect()
}

impl Liquid {
    pub(super) fn shade(self, cells: &[Cell], i: usize, t: f32) -> [u8; 4] {
        let w = usize::from(W);
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let mat = cells[i].mat;
        let above = |d| i.checked_sub(d * w).map_or(mat, |j| cells[j].mat);
        let air = |j| cells.get(j).is_some_and(|c: &Cell| c.mat == MatId::AIR);
        let surface = above(1) == MatId::AIR;
        let lip = (!i.is_multiple_of(w) && air(i - 1)) || (i % w + 1 < w && air(i + 1));
        let falling = lip && (above(1) == mat || air(i + w));
        let depth = [(1, 0.22), (3, 0.46), (7, 0.73), (14, 1.)]
            .into_iter()
            .take_while(|&(d, _)| above(d) == mat)
            .last()
            .map_or(0., |(_, value)| value);
        let [dark, mid, light] = self.tones;
        let swell = (0.17 * x + 1.6 * t + 0.6 * (y * 0.15).sin()).sin();
        let cross = (0.088 * x - 0.23 * y - 1.07 * t).sin();
        let wave = 0.5 + 0.25 * (swell + cross);
        let stripe = (0.83 * y + 1.8 * swell + 2.7 * cross + 1.1 * t).sin();
        let glint = ((wave - 0.57) / 0.35).clamp(0., 1.);
        let lit = ((stripe - 0.78) / 0.21).clamp(0., 1.) * wave;
        let mut body = blend(dark, mid, (0.73 + 0.26 * wave) * (1. - 0.76 * depth));
        body = blend(body, light, lit * (0.44 - 0.31 * depth));
        let mut rim = blend(light, [255; 4], 0.14 + 0.47 * glint);
        match self.style {
            top::CRUST => {
                let fold = (0.28 * x + cross * 2.5 + 0.37 * t).sin() + (0.44 * y - swell).sin();
                let fissure = (1. - fold.abs() / 0.42).max(0.);
                body = blend(blend(dark, mid, 0.48 + 0.22 * fold), light, 0.93 * fissure);
                rim = blend(blend(dark, [0; 4], 0.29), light, fissure);
            }
            top::SHEEN => {
                let film = blend(
                    light,
                    [59, 122, 140, 255],
                    0.5 + 0.5 * (0.34 * x + 1.8 * t + cross).sin(),
                );
                rim = blend(film, [186, 234, 241, 255], 0.4 * glint);
                body = blend(body, film, (1. - depth) * (0.19 + lit * 0.56));
            }
            top::BUBBLES => {
                let lane = (x / 8.).floor();
                let by = y + t * 5. + (lane * 7.7).sin() * 30.;
                let dx = x % 8. - 3.5 - 1.5 * (lane + (by / 11.).floor()).sin();
                let dy = by.rem_euclid(11.) - 5.5;
                if dx * dx + dy * dy < 3.6 {
                    body = if dy < -0.3 || dx < -0.8 {
                        light
                    } else {
                        blend(dark, mid, 0.3)
                    };
                }
            }
            top::MENISCUS => {}
            _ => body = blend(body, light, ((stripe - 0.65) / 0.34).clamp(0., 1.) * 0.62),
        }
        if surface {
            return rim;
        }
        if falling {
            let streak = 0.5 + 0.5 * (y * 0.59 - t * 6.5 + x * 0.35).sin();
            return blend(body, light, 0.15 + 0.5 * streak);
        }
        if cells.get(i + w).is_some_and(|c| c.mat != mat) {
            return blend(body, [0; 4], 0.13);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_liquid_moves_and_follows_the_exposed_surface() {
        let data = crate::scene::GameData::load().unwrap();
        let palette = ramps(&data.set);
        let width = usize::from(W);
        for m in data
            .set
            .materials
            .iter()
            .filter(|m| m.phase == sim::Phase::Liquid)
        {
            let liquid = palette[usize::from(m.id)].unwrap();
            let mut cells = vec![
                Cell {
                    mat: MatId(m.id),
                    ..Cell::AIR
                };
                24 * width
            ];
            cells[..width].fill(Cell::AIR);
            let row = |cells: &[Cell], t| {
                (width..width * 2)
                    .map(|i| liquid.shade(cells, i, t))
                    .collect::<Vec<_>>()
            };
            let initial = row(&cells, 0.);
            assert_ne!(initial, row(&cells, 1.), "{}", m.name);
            cells[..width].fill(Cell {
                mat: MatId(m.id),
                ..Cell::AIR
            });
            assert_ne!(initial, row(&cells, 0.), "{}", m.name);
        }
    }
}

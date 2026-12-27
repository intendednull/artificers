//! The conductive part of a cloud lights up from the point where a bolt entered it.
//! The sim reports the cells it reached, even if the mist has since dispersed.
use super::{Rgba, Vec2};
use crate::game::{Actors, SimClock};
use crate::scene::WorldSource;
use bevy::prelude::{Real, Res, ResMut, Resource, Time};
use sim::{GAS_H, GAS_W, Px, view::Discharge};

const LIFE: f32 = 0.46;
const SPREAD: f32 = 0.16;
const QUIET_SPREAD: f32 = 0.36;
const QUIET_LIFE: f32 = 0.84;
// A single, shared allowance across every active strike. One quad per
// segment, at most three per cell on phones and five on larger displays.
const MAX_CELLS: usize = 256;

#[derive(Default, Resource)]
pub(crate) struct Discharges {
    generation: u64,
    last_tick: u32,
    waves: Vec<Wave>,
    pub sound: Option<Px>,
}

struct Wave {
    age: f32,
    radius: f32,
    cells: Vec<Cell>,
}

struct Cell {
    pos: Vec2,
    parent: usize,
    depth: usize,
    main: bool,
}

fn wave(hit: &Discharge, size: (u16, u16)) -> Option<Wave> {
    let w = usize::from(GAS_W);
    let scale = Vec2::new(
        f32::from(size.0) / f32::from(GAS_W),
        f32::from(size.1) / f32::from(GAS_H),
    );
    // Nearest first. Connect each cell to the first neighbour the flood
    // reached. No sampling the current field or jumping over a gap.
    let mut visited = [u16::MAX; GAS_W as usize * GAS_H as usize];
    let mut cells: Vec<Cell> = Vec::with_capacity(hit.cells.len());
    for &index in &hit.cells {
        let i = usize::from(index);
        let (x, y) = (i % w, i / w);
        let (parent, depth) = if cells.is_empty() {
            (0, 0)
        } else {
            let n = [
                i.checked_sub(w),
                i.checked_sub(1).filter(|_| x > 0),
                (x + 1 < w).then_some(i + 1),
                Some(i + w),
            ]
            .into_iter()
            .flatten()
            .filter_map(|k| visited.get(k).copied())
            .min()?;
            let parent = usize::from(n);
            (parent, cells.get(parent)?.depth + 1)
        };
        *visited.get_mut(i)? = cells.len() as u16;
        let j = ((i * 73) % 11) as f32 / 20. - 0.25;
        let pos = (Vec2::new(x as f32 + j, y as f32 - j) + Vec2::splat(0.5)) * scale;
        cells.push(Cell {
            pos,
            parent,
            depth,
            main: false,
        });
    }
    // Trace a handful of widely separated tips in white. The thinner
    // filaments keep the outline of the entire connected cloud.
    let mut tips: Vec<Vec2> = Vec::new();
    for i in (0..cells.len()).rev() {
        let pos = cells[i].pos;
        if tips.iter().any(|t| t.distance(pos) < scale.x * 3.) {
            continue;
        }
        tips.push(pos);
        let mut k = i;
        while !cells[k].main {
            cells[k].main = true;
            k = cells[k].parent;
        }
        if tips.len() == 6 {
            break;
        }
    }
    let radius = cells.last()?.depth.max(1) as f32;
    Some(Wave {
        age: 0.,
        cells,
        radius,
    })
}

impl Discharges {
    fn advance(&mut self, dt: f32, reduced: bool) {
        self.sound = None;
        self.waves.retain_mut(|wave| {
            wave.age += dt;
            wave.age < if reduced { QUIET_LIFE } else { LIFE }
        });
    }

    fn observe<'a>(
        &mut self,
        tick: u32,
        hits: impl Iterator<Item = &'a Discharge>,
        size: (u16, u16),
    ) {
        let before = std::mem::replace(&mut self.last_tick, tick);
        if tick == before {
            return;
        }
        if tick < before {
            self.waves.clear();
            return;
        }
        // Several hits can share a tick. Read them all before moving on.
        for hit in hits.filter(|h| h.tick > before) {
            if let Some(w) = wave(hit, size) {
                self.sound.get_or_insert(hit.at);
                if self.waves.len() == Discharge::KEPT {
                    self.waves.remove(0);
                }
                self.waves.push(w);
            }
        }
        if self.sound.is_some() {
            // Give smaller clouds their full share first. A prefix of
            // the flood always stays connected to the strike.
            self.waves.sort_by_key(|w| w.cells.len());
            let mut left = MAX_CELLS;
            let mut remaining = self.waves.len();
            for w in &mut self.waves {
                w.cells.truncate(left / remaining);
                left -= w.cells.len();
                remaining -= 1;
                w.radius = w.cells.last().map_or(1, |c| c.depth.max(1)) as f32;
            }
            self.waves.sort_by(|a, b| b.age.total_cmp(&a.age));
        }
    }

    pub fn preview(&mut self, sim: &sim::Sim, reduced: bool) {
        self.advance(1. / 60., reduced);
        self.observe(sim.tick_count(), sim.recent_discharges(), sim.size());
    }

    // Equal endpoints are a single square of the given width.
    pub fn draw(&self, reduced: bool, phone: bool, mut line: impl FnMut(Vec2, Vec2, f32, Rgba)) {
        for wave in &self.waves {
            for (i, cell) in wave.cells.iter().enumerate() {
                let (spread, life) = if reduced {
                    (QUIET_SPREAD, QUIET_LIFE)
                } else {
                    (SPREAD, LIFE)
                };
                let arrival = spread * cell.depth as f32 / wave.radius;
                let age = wave.age - arrival;
                if age < 0. {
                    continue;
                }
                // The quiet wave takes longer to cross the mist. Each branch
                // comes up gently and falls once, without a white core or spark.
                let rise = if reduced { 0.11 } else { 0. };
                let fade = if age < rise {
                    age / rise
                } else {
                    (1. - (age - rise) / (life - arrival - rise)).clamp(0., 1.)
                };
                let p = cell.pos;
                let light = |rgb: [u8; 3], alpha: f32| -> Rgba {
                    [rgb[0], rgb[1], rgb[2], (alpha * fade) as u8]
                };
                if reduced {
                    line(p, p, 7., light([63, 196, 255], 42.));
                } else {
                    let peak = (1. - age / 0.12).max(0.);
                    if phone {
                        line(p, p, 11., light([65, 168, 255], 76. + peak * 47.));
                    } else {
                        line(p, p, 13., light([65, 135, 255], 27. + peak * 47.));
                        line(p, p, 9., light([63, 196, 255], 66.));
                    }
                }
                if i == 0 && !reduced && age < 0.12 {
                    let c = light([236, 255, 255], 230.);
                    line(p - Vec2::X * 8., p + Vec2::X * 8., 1., c);
                    line(p - Vec2::Y * 8., p + Vec2::Y * 8., 3., c);
                    continue;
                }
                let from = wave.cells[cell.parent].pos;
                let d = p - from;
                let bend = d.normalize_or_zero().perp() * if i % 2 == 0 { 1.6 } else { -1.6 };
                let mid = from + d * 0.5 + bend;
                let color = if reduced {
                    light([92, 215, 246], 158.)
                } else if cell.main {
                    if !phone {
                        line(from, p, 3., light([40, 160, 255], 110.));
                    }
                    light([233, 255, 255], 255.)
                } else {
                    light([95, 223, 255], 150.)
                };
                line(from, mid, 1., color);
                line(mid, p, 1., color);
            }
        }
    }
}

/// Feed the same strike to the renderer and the sound director, once per frame.
pub(crate) fn update(
    mut fx: ResMut<Discharges>,
    source: Res<WorldSource>,
    clock: Res<SimClock>,
    actors: Res<Actors>,
    cfg: Res<crate::config::Config>,
    time: Res<Time<Real>>,
) {
    let tick = match &*source {
        WorldSource::Match(m) => m.tick,
        WorldSource::Sim { sim, .. } => sim.tick_count(),
        WorldSource::Synthetic { .. } => 0,
    };
    // A new match, a rejoin and a replay seek present a snapshot, not
    // fresh strikes. A pause at the same tick still lets existing light fade.
    if fx.generation != actors.match_generation
        || (clock.frame_ticks.is_empty() && tick != fx.last_tick)
    {
        *fx = Discharges {
            generation: actors.match_generation,
            last_tick: tick,
            ..Default::default()
        };
        return;
    }
    fx.advance(time.delta_secs().min(0.05), cfg.fx.reduced_flash);
    match &*source {
        WorldSource::Match(m) => fx.observe(tick, m.discharges.iter(), actors.size),
        WorldSource::Sim { sim, .. } => fx.observe(tick, sim.recent_discharges(), actors.size),
        WorldSource::Synthetic { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tick: u32, y: u16) -> Discharge {
        Discharge {
            tick,
            at: Px {
                x: 28,
                y: i32::from(y) * 8 + 4,
            },
            cells: (3..18).map(|x| y * GAS_W + x).collect(),
        }
    }

    #[test]
    fn a_bolt_lights_the_connected_cloud_once_and_quiet_mode_has_no_white_flash() {
        let hit = row(1, 3);
        let mut fx = Discharges::default();
        fx.observe(30, [&hit].into_iter(), (512, 288));
        assert_eq!(fx.waves.len(), 1);
        assert!(fx.sound.is_some());
        assert_eq!(fx.waves[0].cells.len(), 15);
        let paint = |f: &Discharges, quiet| {
            let mut xmax = 0;
            let mut white = 0;
            f.draw(quiet, false, |p, _, _, c| {
                xmax = xmax.max(p.x as i32);
                if c[0] > 200 {
                    white += 1;
                }
            });
            (xmax, white)
        };
        let first = paint(&fx, false);
        assert!(first.0 < 50 && first.1 > 0);
        fx.advance(SPREAD, false);
        assert!(fx.sound.is_none());
        let full = paint(&fx, false);
        assert!(full.0 > 130 && full.0 < 151 && full.1 > 0);
        assert_eq!(paint(&fx, true).1, 0);
        assert!(
            paint(&fx, true).0 < 100,
            "the slower wave is still travelling"
        );
        fx.advance(QUIET_SPREAD - SPREAD + 0.11, true);
        let quiet = paint(&fx, true);
        assert!(quiet.0 > 130 && quiet.1 == 0);
        fx.advance(QUIET_LIFE, true);
        assert_eq!(paint(&fx, false), (0, 0));
        fx.observe(31, [&hit].into_iter(), (512, 288));
        assert!(fx.waves.is_empty());
        assert!(fx.sound.is_none());
    }

    #[test]
    fn catch_up_keeps_simultaneous_strikes_once_within_the_phone_and_desktop_budgets() {
        for size in [(512, 288), (1024, 576)] {
            let mut fx = Discharges::default();
            let hits: Vec<_> = (0..4)
                .map(|i| {
                    let mut hit = row(15, 1 + 8 * i);
                    hit.cells = (0..256)
                        .map(|k| (1 + 8 * i + k / 32) * GAS_W + 1 + k % 32)
                        .collect();
                    hit
                })
                .collect();
            fx.observe(44, hits.iter(), size);
            assert_eq!(fx.sound, Some(hits[0].at));
            assert_eq!(fx.waves.len(), 4);
            assert!(fx.waves.iter().all(|w| w.cells.len() == 64));
            fx.advance(SPREAD, false);
            fx.observe(45, hits.iter(), size);
            assert!(fx.sound.is_none());
            assert_eq!(fx.waves.len(), 4);
            for (phone, limit) in [(true, 768), (false, 1280)] {
                for quiet in [false, true] {
                    let mut count = 0;
                    fx.draw(quiet, phone, |_, _, _, _| count += 1);
                    assert!((1..=limit).contains(&count), "{count}");
                }
            }
        }
    }

    #[test]
    fn a_paid_line_through_real_mist_fires_the_effect_but_its_own_pulse_does_not() {
        use sim::{Act, Level, MatchInit, MatchMode, Sim, TickInput, WindPreset};
        let data = crate::scene::GameData::load().unwrap();
        let t = &data.tables;
        let mut init = MatchInit::duel(33, t);
        init.config.mode = MatchMode::Sandbox;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(512, 288);
        // The outer gas cells are solid. Keep the aim line in the playable
        // part of the field and the two launches at the same height.
        init.level.cells[181 * 512..].fill(sim::MatId(1));
        init.level.spawns = vec![(32, 180)];
        init.seats.truncate(1);
        let book = &mut init.seats[0].spellbook;
        for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
            slot.0.clear();
        }
        book.spells[0] =
            content::starter::recipe(t, 0, "gas element:Electricity duration_up").unwrap();
        book.spells[1] =
            content::starter::recipe(t, 1, "line element:Electricity range_up").unwrap();
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut fx = Discharges::default();
        let mut bolts = 0;
        let mut view = crate::scene::MatchView::new(1, &sim, vec![], None);
        for tick in 0..160 {
            let mut ev = vec![];
            let act = match tick {
                1 => Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true))),
                36 => Some(Act::Cast {
                    slot: 0,
                    power: 100,
                }),
                80 | 96 | 126 | 150 => Some(Act::Cast {
                    slot: 1,
                    power: 100,
                }),
                _ => None,
            };
            sim.tick(
                TickInput {
                    act,
                    ..Default::default()
                },
                &mut ev,
            );
            fx.preview(&sim, false);
            let expected = sim.recent_discharges().find(|d| d.tick == sim.tick_count());
            assert_eq!(fx.sound, expected.map(|d| d.at), "step {tick}");
            if fx.sound.is_some() {
                assert!(tick >= 80);
                bolts += 1;
                view.sync(&mut sim, None, false);
                assert_eq!(view.tick, sim.tick_count());
                assert!(view.discharges.iter().eq(sim.recent_discharges()));
                view.discharges.clear();
                view.refresh_actors(&sim);
                assert!(view.discharges.iter().eq(sim.recent_discharges()));
            }
        }
        assert!(bolts > 0);
    }
}

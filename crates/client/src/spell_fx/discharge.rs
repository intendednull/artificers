//! The conductive part of a cloud lights up from the point where a bolt entered it.
//! Gas snapshots are the visible, post-step field. This never decides who was hit.
use super::{Rect, Rgba, Vec2, point};
use crate::game::{Actors, SimClock};
use crate::scene::WorldSource;
use bevy::prelude::{Real, Res, ResMut, Resource, Time};
use sim::{BodyId, GasSnapshot, Px, SimEvent, view::EmitterHead};

const LIFE: f32 = 0.46;
const SPREAD: f32 = 0.16;
const QUIET_SPREAD: f32 = 0.36;
const QUIET_LIFE: f32 = 0.84;
const MAX_CELLS: usize = 256;

#[derive(Default, Resource)]
pub(crate) struct Discharges {
    generation: u64,
    balls: Vec<u32>,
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

// The field spends 280 units of brine on a discharge and adds a gust of
// 2200. Read the remnant, allowing a few steps of drift between frames.
fn wave(g: &GasSnapshot, size: (u16, u16), from: Vec2, to: Vec2) -> Option<Wave> {
    let w = usize::from(g.w);
    let h = usize::from(g.h);
    if w < 3 || h < 3 || w * h > usize::from(sim::GAS_W) * usize::from(sim::GAS_H) {
        return None;
    }
    let scale = Vec2::new(f32::from(size.0) / w as f32, f32::from(size.1) / h as f32);
    let conducting = |i: usize| g.brine[i] >= 20 && g.gust[i] >= 350;
    let steps = (from.distance(to) / 4.).ceil().clamp(1., 512.) as usize;
    let seed = (0..=steps).find_map(|k| {
        let p = from.lerp(to, k as f32 / steps as f32) / scale;
        let (x, y) = (p.x as usize, p.y as usize);
        (y.saturating_sub(1).max(1)..=(y + 1).min(h - 2)).find_map(|r| {
            (x.saturating_sub(1).max(1)..=(x + 1).min(w - 2))
                .map(|c| r * w + c)
                .find(|&i| conducting(i) && g.brine[i] >= 50)
        })
    })?;
    // A breadth-first tree gives an arrival time and an unbroken path
    // back to the strike for each fork. Never bridge a clear gap.
    let mut seen = vec![false; w * h];
    seen[seed] = true;
    let mut queue = vec![(seed, 0, 0usize)];
    let mut cells = Vec::new();
    while cells.len() < queue.len() {
        let parent_index = cells.len();
        let (i, parent, depth) = queue[parent_index];
        let (x, y) = (i % w, i / w);
        let j = ((i * 73) % 11) as f32 / 20. - 0.25;
        let pos = (Vec2::new(x as f32 + j, y as f32 - j) + Vec2::splat(0.5)) * scale;
        cells.push(Cell {
            pos,
            parent,
            depth,
            main: false,
        });
        for n in [i - 1, i + 1, i - w, i + w] {
            if queue.len() >= MAX_CELLS {
                break;
            }
            if !seen[n] && n % w > 0 && n % w < w - 1 && n / w > 0 && n / w < h - 1 && conducting(n)
            {
                seen[n] = true;
                queue.push((n, parent_index, depth + 1));
            }
        }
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

    // A Line and its instantaneous arc have separate body IDs. Only the
    // bought Line has a LineFlash. The plume's automatic pulse has none.
    fn rays(
        &self,
        events: &[SimEvent],
        electric: impl Fn(BodyId) -> bool,
        rays: &mut Vec<(Vec2, Vec2)>,
    ) {
        for (k, event) in events.iter().enumerate() {
            if rays.len() >= 32 {
                break;
            }
            if let SimEvent::Impact { body, at, .. } = *event {
                if self.balls.contains(&body.0) {
                    rays.push((point(at), point(at)));
                } else if electric(body)
                    && let Some(from) = events[..k].iter().rev().find_map(|e| match *e {
                        SimEvent::BodySpawned { body: id, at } if id == body => Some(at),
                        _ => None,
                    })
                {
                    rays.push((point(from), point(at)));
                }
            }
        }
    }

    fn strike(&mut self, gas: &GasSnapshot, size: (u16, u16), rays: &[(Vec2, Vec2)]) {
        for &(a, b) in rays {
            if self.waves.len() >= 4 {
                break;
            }
            let Some(w) = wave(gas, size, a, b) else {
                continue;
            };
            let p = w.cells[0].pos;
            if self.waves.iter().any(|other| {
                other.age < 0.14 && other.cells.iter().any(|c| c.pos.distance_squared(p) < 9.)
            }) {
                continue;
            }
            self.sound.get_or_insert(Px {
                x: p.x as i32,
                y: p.y as i32,
            });
            self.waves.push(w);
        }
    }

    pub fn preview(
        &mut self,
        sim: &sim::Sim,
        events: &[SimEvent],
        size: (u16, u16),
        reduced: bool,
    ) {
        self.advance(1. / 60., reduced);
        let mut rays = Vec::new();
        self.rays(
            events,
            |id| sim.recent_lines().any(|l| l.body == id && l.lightning),
            &mut rays,
        );
        self.balls.clear();
        for b in sim.body_adornments() {
            if b.emitter == EmitterHead::Ball && b.lightning {
                self.balls.push(b.id);
            }
        }
        if !rays.is_empty()
            && let Some(g) = sim.gas_snapshot()
        {
            self.strike(&g, size, &rays);
        }
    }

    pub fn draw(&self, reduced: bool, rect: &mut Rect<'_>) {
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
                let side = if reduced { 7 } else { 9 };
                if !reduced {
                    // One local bloom per cell, with no full-screen flash or strobe.
                    let peak = (1. - age / 0.12).max(0.);
                    rect(
                        p.x as i32 - 6,
                        p.y as i32 - 6,
                        13,
                        13,
                        light([65, 135, 255], 27. + peak * 47.),
                    );
                }
                rect(
                    p.x as i32 - side / 2,
                    p.y as i32 - side / 2,
                    side,
                    side,
                    light([63, 196, 255], if reduced { 42. } else { 66. }),
                );
                let from = wave.cells[cell.parent].pos;
                let d = p - from;
                let steps = d.length().ceil().clamp(1., 24.) as usize;
                let bend = d.normalize_or_zero().perp() * if i % 2 == 0 { 1.6 } else { -1.6 };
                for k in 0..=steps {
                    let f = k as f32 / steps as f32;
                    let v = from + d * f + bend * (1. - (2. * f - 1.).abs());
                    let (x, y) = (v.x.round() as i32, v.y.round() as i32);
                    if cell.main && !reduced {
                        rect(x - 1, y - 1, 3, 3, light([40, 160, 255], 110.));
                    }
                    let color = if reduced {
                        light([92, 215, 246], 158.)
                    } else if cell.main {
                        light([233, 255, 255], 255.)
                    } else {
                        light([95, 223, 255], 150.)
                    };
                    rect(x, y, 1, 1, color);
                }
                if cell.main && !reduced && age < 0.12 && (i == 0 || i % 7 == 0) {
                    let r = if i == 0 { 8 } else { 3 };
                    let c = light([236, 255, 255], 230.);
                    rect(p.x as i32 - r, p.y as i32, r * 2 + 1, 1, c);
                    rect(p.x as i32, p.y as i32 - r, r * 2 / 8 + 1, r * 2 + 1, c);
                }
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
    if fx.generation != actors.match_generation {
        *fx = Discharges {
            generation: actors.match_generation,
            ..Default::default()
        };
    }
    fx.advance(time.delta_secs().min(0.05), cfg.fx.reduced_flash);
    if clock.frame_ticks.is_empty() {
        return;
    }
    let mut rays = Vec::new();
    for (_, events) in &clock.frame_ticks {
        fx.rays(
            events,
            |id| source.line_flash(id).is_some_and(|l| l.lightning),
            &mut rays,
        );
    }
    fx.balls.clear();
    source.for_each_emitter(|b| {
        if b.emitter == EmitterHead::Ball && b.lightning {
            fx.balls.push(b.id);
        }
    });
    if rays.is_empty() {
        return;
    }
    let owned;
    let gas = match &*source {
        WorldSource::Match(m) => m.gas.as_ref(),
        WorldSource::Sim { sim, .. } => {
            owned = sim.gas_snapshot();
            owned.as_ref()
        }
        WorldSource::Synthetic { .. } => None,
    };
    if let Some(g) = gas {
        fx.strike(g, actors.size, &rays);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bolt_lights_the_connected_cloud_once_and_quiet_mode_has_no_white_flash() {
        let mut g = GasSnapshot {
            w: 24,
            h: 8,
            tick: 0,
            vx: vec![],
            vy: vec![],
            neutral: vec![],
            ether: vec![],
            flame: vec![],
            steam: vec![],
            miasma: vec![],
            flavor: vec![],
            gust: vec![0; 192],
            brine: vec![0; 192],
        };
        for x in (3..18).chain(20..23) {
            g.brine[x + 72] = 700;
            g.gust[x + 72] = 1900;
        }
        let ray = (Vec2::new(2., 28.), Vec2::new(190., 28.));
        let mut fx = Discharges::default();
        fx.strike(&g, (192, 64), &[ray, ray]);
        assert_eq!(fx.waves.len(), 1);
        assert!(fx.sound.is_some());
        assert_eq!(fx.waves[0].cells.len(), 15);
        let paint = |f: &Discharges, quiet| {
            let mut xmax = 0;
            let mut white = 0;
            f.draw(quiet, &mut |x, _, _, _, c| {
                xmax = xmax.max(x);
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
        g.gust.fill(0);
        fx.strike(&g, (192, 64), &[ray]);
        assert!(fx.waves.is_empty());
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
        let mut casts = Vec::new();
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
            let attempted = act.is_some();
            sim.tick(
                TickInput {
                    act,
                    ..Default::default()
                },
                &mut ev,
            );
            if attempted {
                let sizes = sim
                    .gas_snapshot()
                    .map(|g| (g.brine.into_iter().max(), g.gust.into_iter().max()));
                casts.push((
                    tick,
                    sim.artificers()[0].pos,
                    ev.iter()
                        .filter(|e| {
                            matches!(e, SimEvent::Cast { .. } | SimEvent::InputRejected { .. })
                        })
                        .cloned()
                        .collect::<Vec<_>>(),
                    sizes,
                    sim.recent_lines().count(),
                ));
            }
            fx.preview(&sim, &ev, (512, 288), false);
            if fx.sound.is_some() {
                assert!(tick >= 80);
                bolts += 1;
            }
        }
        assert!(bolts > 0, "{casts:?}");
    }

    // ---- review probe, throwaway
    use sim::{Act, Level, MatchInit, MatchMode, Sim, TickInput, WindPreset};
    fn arena(specs: &[&str], pit: Option<&str>) -> (std::sync::Arc<sim::Tables>, Sim) {
        let data = crate::scene::GameData::load().unwrap();
        let t = data.tables.clone();
        let mut init = MatchInit::duel(33, &t);
        init.config.mode = MatchMode::Sandbox;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(512, 288);
        init.level.cells[181 * 512..].fill(sim::MatId(1));
        init.level.spawns = vec![(32, 180)];
        if let Some(m) = pit {
            for y in 181..184 {
                for x in 10..60 {
                    init.level.cells[y * 512 + x] = data.mat(m);
                }
            }
        }
        init.seats.truncate(1);
        let book = &mut init.seats[0].spellbook;
        for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
            slot.0.clear();
        }
        for (i, spec) in specs.iter().enumerate() {
            book.spells[i] = content::starter::recipe(&t, i, spec).unwrap();
        }
        let sim = Sim::new(t.clone(), &init).unwrap();
        (t, sim)
    }
    fn go(sim: &mut Sim, act: Option<Act>) -> Vec<SimEvent> {
        let mut ev = vec![];
        sim.tick(
            TickInput {
                act,
                ..Default::default()
            },
            &mut ev,
        );
        ev
    }
    fn cast(slot: u8) -> Option<Act> {
        Some(Act::Cast { slot, power: 100 })
    }

    #[test]
    fn review_probe_discharge() {
        use std::fmt::Write;
        let mut out = String::new();
        let delays = [0usize, 1, 2, 3, 5, 7, 10, 13, 15, 16, 17, 20, 30, 43];
        for gas in [
            "gas element:Electricity duration_up",
            "gas element:Electricity",
            "gas element:Acid duration_up",
        ] {
            for blow in [false, true] {
                let (t, mut sim) = arena(&[gas, "line element:Electricity range_up"], None);
                go(
                    &mut sim,
                    Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true))),
                );
                for _ in 0..35 {
                    go(&mut sim, None);
                }
                go(&mut sim, cast(0));
                let _ = writeln!(out, "== {gas} blow={blow} delays {delays:?}");
                let mut seen = vec![(0, 0); delays.len()];
                let mut false_pos = vec![0; delays.len()];
                let mut never = 0;
                for k in 1..700 {
                    if blow && k % 60 == 50 {
                        go(&mut sim, Some(Act::Swift { power: 100 }));
                    } else {
                        go(&mut sim, None);
                    }
                    if k % 7 != 0 {
                        continue;
                    }
                    let mut s = Sim::restore(t.clone(), &sim.snapshot()).unwrap();
                    let before = s.gas_snapshot();
                    let ev = go(&mut s, cast(1));
                    let Some(line) = s.recent_lines().find(|l| l.lightning) else {
                        never += 1;
                        continue;
                    };
                    let _ = line;
                    let (truth, brine) = match (before, s.gas_snapshot()) {
                        (Some(a), Some(b)) => (
                            (0..a.gust.len())
                                .filter(|&i| b.gust[i].saturating_sub(a.gust[i]) >= 1200)
                                .count(),
                            a.brine.iter().copied().max().unwrap(),
                        ),
                        _ => (0, 0),
                    };
                    let mut row = String::new();
                    for d in 0..=43usize {
                        if d > 0 {
                            go(&mut s, None);
                        }
                        let Some(j) = delays.iter().position(|&x| x == d) else {
                            continue;
                        };
                        let mut fx = Discharges::default();
                        let mut rays = vec![];
                        fx.rays(
                            &ev,
                            |id| s.recent_lines().any(|l| l.body == id && l.lightning),
                            &mut rays,
                        );
                        if let Some(g) = s.gas_snapshot() {
                            fx.strike(&g, (512, 288), &rays);
                        }
                        let n = fx.waves.first().map_or(0, |w| w.cells.len());
                        if truth > 0 {
                            seen[j].1 += 1;
                            seen[j].0 += usize::from(n > 0);
                        } else {
                            false_pos[j] += usize::from(n > 0);
                        }
                        let _ = write!(row, " {n}");
                    }
                    if k % 49 == 0 {
                        let _ = writeln!(out, "k{k} brine{brine} truth{truth}:{row}");
                    }
                }
                let _ = writeln!(
                    out,
                    "FOUND of real, by delay {seen:?}\nINVENTED {false_pos:?} no-line {never}"
                );
            }
        }
        // Quads of the largest waves.
        for size in [(512u16, 288u16), (1024, 576)] {
            let mut g = GasSnapshot {
                w: 64,
                h: 36,
                tick: 0,
                vx: vec![],
                vy: vec![],
                neutral: vec![],
                ether: vec![],
                flame: vec![],
                steam: vec![],
                miasma: vec![],
                flavor: vec![],
                gust: vec![2000; 2304],
                brine: vec![700; 2304],
            };
            for y in [8usize, 17, 26] {
                for x in 0..64 {
                    g.brine[y * 64 + x] = 0;
                }
            }
            let mut fx = Discharges::default();
            let cy = f32::from(size.1) / 36.;
            let rays: Vec<_> = [4., 13., 22., 31.]
                .iter()
                .map(|r| {
                    let p = Vec2::new(f32::from(size.0) / 2., r * cy);
                    (p, p)
                })
                .collect();
            fx.strike(&g, size, &rays);
            let mut most = 0;
            let mut quiet = 0;
            for _ in 0..28 {
                let mut n = 0;
                fx.draw(false, &mut |_, _, _, _, _| n += 1);
                most = most.max(n);
                let mut n = 0;
                fx.draw(true, &mut |_, _, _, _, _| n += 1);
                quiet = quiet.max(n);
                fx.advance(1. / 60., false);
            }
            let cells: Vec<_> = fx.waves.iter().map(|w| w.cells.len()).collect();
            let _ = writeln!(
                out,
                "QUADS {size:?} cells {cells:?} most {most} quiet {quiet}"
            );
        }
        panic!("{out}");
    }

    #[test]
    fn review_probe_together() {
        use std::fmt::Write;
        let mut out = String::new();
        for (pit, spec) in [
            (None, "gas element:Electricity duration_up"),
            (Some("Lava"), "gas element:Electricity duration_up"),
            (Some("Acid"), "gas element:Electricity duration_up"),
            (Some("Lava"), "gas element:Water duration_up"),
            (Some("Lava"), "gas element:Slime duration_up"),
        ] {
            let (_, mut sim) = arena(&[spec], pit);
            go(
                &mut sim,
                Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true))),
            );
            let _ = writeln!(out, "== pit {pit:?} {spec}");
            for tick in 0..300 {
                // Recast often, so the cloud stays round the caster.
                let act = (tick >= 75 && tick % 40 == 0).then(|| Act::Cast {
                    slot: 0,
                    power: 100,
                });
                let ev = go(&mut sim, act);
                let hits: Vec<_> = ev
                    .iter()
                    .filter_map(|e| match *e {
                        SimEvent::Damage {
                            amount,
                            kind,
                            ticked,
                            ..
                        } => Some((kind, amount, ticked)),
                        _ => None,
                    })
                    .collect();
                if !hits.is_empty() {
                    let st: Vec<_> = sim.artificers().iter().map(|a| (a.hp, a.pos)).collect();
                    let _ = writeln!(out, "t{tick} {hits:?} {st:?}");
                }
            }
        }
        panic!("{out}");
    }
}

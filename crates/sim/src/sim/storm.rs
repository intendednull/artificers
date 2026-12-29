//! Prototype, CD §1.4. The two finales are mutually exclusive. Reuse the
//! snapshotted rise counter for elapsed storm ticks, never the tide height.
use super::{Sim, actors::NO_SEAT, ca, status};
use crate::{Calamity, DamageCause, DamageKind, MatId, MatchMode, Phase, SimEvent};

// Prototype bindings to materials.ron and blasts.ron, pending authored properties.
const ACID: MatId = MatId(17);
const OIL: MatId = MatId(16);
const EMBER: MatId = MatId(11);
const FIRE: MatId = MatId(26);
const CURRENT: MatId = MatId(27);
const METEOR: u8 = 5;

impl Sim {
    pub const STORM_WARNING: u16 = 180;
    pub const STORM_BAND: u16 = 420;
    pub const STORM_HEAT: u16 = Self::STORM_WARNING + 6 * Self::STORM_BAND;

    pub fn storm_ticks(&self) -> Option<u16> {
        let s = &self.state;
        (s.config.mode != MatchMode::Sandbox
            && s.turn.sudden_death
            && s.config.sudden_death.calamity == Some(Calamity::AlchemicalStorm))
        .then_some(s.turn.tide_round)
    }

    /// The same seeded lanes for the warning and hit. Each spans one
    /// quarter of the map. The second pass shifts the entire pattern.
    pub fn storm_lane(&self, beat: u16) -> u16 {
        let width = self.state.w.max(1);
        let key = ca::tick_key(self.state.seed, u32::from(beat), 0x5241_494e);
        let offset = (key as u16) % (width / 4).max(1);
        (width / 4) * (beat % 4) + offset
    }

    // Some arenas have a continuous stone or bedrock ceiling. Find the underside
    // of that ceiling only. Shelves further down still catch the weather.
    fn sky(&self, x: u16) -> u16 {
        let limit = self.state.h.min(96);
        (0..limit)
            .find(|&y| self.info(self.state.cells[self.idx(x, y)].mat).phase != Phase::Solid)
            .unwrap_or(limit)
    }

    /// Reach the first surface, ignoring isolated droplets crossing the lane.
    pub fn storm_surface(&self, x: u16) -> u16 {
        let (w, h) = self.size();
        if x >= w || h == 0 {
            return 0;
        }
        let mut wet = 0;
        for y in self.sky(x)..h {
            match self.info(self.state.cells[self.idx(x, y)].mat).phase {
                Phase::Solid => return y,
                Phase::Liquid => {
                    wet += 1;
                    if wet == 8 {
                        return y - 7;
                    }
                }
                _ => wet = 0,
            }
        }
        h - 1
    }

    // The last embers seek the highest survivor, so diving into the chemical
    // mix can buy time. Break equal heights with a stable seeded order.
    fn exposed(&self) -> Option<usize> {
        self.state
            .artificers
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.standing()
                    && a.seat != NO_SEAT
                    && self.state.turn.removed & (1 << (a.seat & 7)) == 0
            })
            .min_by_key(|(_, a)| {
                (
                    a.centre().y,
                    ca::cell_rng(self.state.seed, u16::from(a.id), 0),
                )
            })
            .map(|(i, _)| i)
    }

    pub fn storm_target(&self) -> Option<crate::Px> {
        self.exposed().map(|i| self.state.artificers[i].centre())
    }

    pub(super) fn step_storm(&mut self, out: &mut Vec<SimEvent>) {
        let Some(age) = self.storm_ticks() else {
            return;
        };
        self.state.turn.tide_round = age.saturating_add(1);
        if age < Self::STORM_WARNING
            || (self.state.config.mode != MatchMode::Live && self.match_decided())
        {
            return;
        }
        if age >= Self::STORM_HEAT {
            // The burn reaches through a shield or sealed roof. The blast can
            // throw the target higher, or cut a way down to shelter.
            if (age % 60 == 59 || age == u16::MAX)
                && let Some(i) = self.exposed()
            {
                let a = &mut self.state.artificers[i];
                let p = a.centre();
                let loss = a.max_hp.div_ceil(3).min(a.hp);
                status::deal(
                    a,
                    loss,
                    DamageKind::Burn,
                    DamageCause::Contact { mat: FIRE },
                    None,
                    out,
                );
                self.ember_impact(
                    p.x.clamp(0, i32::from(self.state.w.saturating_sub(1))) as u16,
                    p.y.clamp(0, i32::from(self.state.h.saturating_sub(1))) as u16,
                );
            }
            return;
        }
        let elapsed = age - Self::STORM_WARNING;
        let band = elapsed / Self::STORM_BAND;
        let phase = band % 3;
        let within = elapsed % Self::STORM_BAND;
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return;
        }
        if within.is_multiple_of(if band < 3 { 9 } else { 6 }) {
            let key = ca::tick_key(self.state.seed, u32::from(elapsed), 0x534b_5921);
            let mat = match phase {
                0 => ACID,
                1 => OIL,
                _ => EMBER,
            };
            // Short broken streaks. Never overwrite a roof or a player-built dam.
            for lane in (0..width).step_by(40) {
                let x = lane.saturating_add((ca::cell_rng(key, lane, 0) % 40) as u16);
                for dx in 0..2 {
                    let x = x.saturating_add(dx);
                    if x >= width {
                        break;
                    }
                    let sky = self.sky(x);
                    for y in sky..height.min(sky + 5) {
                        if self.state.cells[self.idx(x, y)].mat != MatId::AIR {
                            break;
                        }
                        self.paint_cell(x, y, mat);
                    }
                }
            }
        }
        if phase == 0 || within % 105 != 90 {
            return;
        }
        let x = self.storm_lane(elapsed / 105);
        let floor = self.storm_surface(x);
        if phase == 1 {
            let sky = self.sky(x);
            for y in sky..floor {
                if self.state.cells[self.idx(x, y)].mat == MatId::AIR {
                    self.paint_cell(x, y, CURRENT)
                }
            }
            for a in &mut self.state.artificers {
                let p = a.centre();
                if a.standing() && p.x.abs_diff(i32::from(x)) <= 14 && p.y <= i32::from(floor) + 6 {
                    status::hurt(
                        &self.tables,
                        a,
                        42,
                        DamageKind::Shock,
                        DamageCause::Arc,
                        None,
                        out,
                    );
                }
            }
            // A bolt sets the neighbouring fuel alight without erasing the struck pool.
            if floor > sky {
                self.paint_cell(x, floor - 1, FIRE)
            }
        } else {
            self.ember_impact(x, floor);
        }
    }

    fn ember_impact(&mut self, x: u16, floor: u16) {
        if self.tables.blasts.get(usize::from(METEOR)).is_some() {
            self.enqueue(ca::Effect::Explode {
                x,
                y: floor,
                blast: METEOR,
                impulse_pct: 130,
                power_pct: 150,
                crater_pct: 130,
                share: (0, 1),
                by: NO_SEAT,
                chain: false,
            });
        }
    }
}

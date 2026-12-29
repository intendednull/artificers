//! CD §1.4. The forecast is derived from the same round and world clock as
//! the strikes. There are no extra timers to synchronise or restore.
use super::{Sim, actors::NO_SEAT, ca, status};
use crate::{
    Calamity, DamageCause, DamageKind, MatId, MatchMode, Phase, SimEvent, StormCue,
    tables::{CalamityProps, StormProps},
};

impl Sim {
    pub const STORM_WARNING: u16 = 180;
    pub const STORM_BAND: u16 = 420;
    pub const STORM_HEAT: u16 = Self::STORM_WARNING + 6 * Self::STORM_BAND;

    pub fn storm_props(&self) -> Option<StormProps> {
        if self.state.config.sudden_death.calamity != Some(Calamity::AlchemicalStorm) {
            return None;
        }
        match self.tables.calamity(Calamity::AlchemicalStorm) {
            Some(CalamityProps::AlchemicalStorm(p)) => Some(*p),
            _ => None,
        }
    }

    /// The distance to the outer edge of the shockwave, beyond its crater.
    pub fn storm_meteor_reach(&self) -> Option<u16> {
        let blast = self
            .tables
            .blasts
            .get(usize::from(self.storm_props()?.meteor))?;
        u16::try_from(super::actors::blast_reach(blast, 130, 1)).ok()
    }

    pub(super) fn live_warning_tick(&self) -> u32 {
        let w = self.state.w;
        let Some(p) = self.storm_props() else {
            return super::live::live_sd_params(w).0;
        };
        let tier = if w <= 640 {
            0
        } else if w <= 896 {
            1
        } else {
            2
        };
        let times = if self.state.config.live_rules == crate::LiveRules::Leader {
            p.crown_seconds
        } else {
            p.live_seconds
        };
        u32::from(times[tier]) * crate::TICKS_PER_SECOND
    }

    pub(super) fn warn_turn_storm(&mut self, out: &mut Vec<SimEvent>) {
        let s = &self.state;
        if s.config.mode != MatchMode::Sandbox
            && s.config.mode != MatchMode::Live
            && self.storm_props().is_some()
            && !s.turn.sudden_death
            && s.turn.round >= s.config.sudden_death.start_round.saturating_sub(1)
        {
            let round = s.turn.round;
            self.state.turn.sudden_death = true;
            out.push(SimEvent::SuddenDeath { round });
        }
    }

    /// Position in the weather sequence. Live advances one tick at a time.
    /// Each turn plays an equal opening slice of its round's band. A long
    /// flight, a long aim or an early pass cannot change another seat's share.
    pub fn storm_ticks(&self) -> Option<u16> {
        let s = &self.state;
        if !s.turn.sudden_death || s.config.mode == MatchMode::Sandbox {
            return None;
        }
        self.storm_props()?;
        if s.config.mode == MatchMode::Live {
            let age = s.tick.saturating_sub(self.live_warning_tick() + 1);
            // Keep the initial three seconds of the barrage distinct for
            // the banner. Fold only complete periods after that.
            let repeat = Self::STORM_HEAT + 180;
            return Some(if age < u32::from(repeat) {
                age as u16
            } else {
                repeat + (age % 60) as u16
            });
        }
        let first = s.config.sudden_death.start_round.max(2);
        if s.turn.round < first {
            return Some(0);
        }
        let band = (s.turn.round - first).min(6);
        Some(
            Self::STORM_WARNING
                + band * Self::STORM_BAND
                + s.turn.world.min(crate::WORLD_TICKS_PER_TURN),
        )
    }

    /// The same seeded lanes for the warning and hit. Each spans one
    /// quarter of the map. The second pass shifts the entire pattern.
    pub fn storm_lane(&self, beat: u16) -> u16 {
        let width = self.state.w.max(1);
        let key = ca::tick_key(
            self.state.seed,
            u32::from(beat),
            0x5241_494e ^ (u64::from(self.state.turn.turn) << 32),
        );
        let offset = (key as u16) % (width / 4).max(1);
        // A turn has room for two strikes. Cross the centre on the
        // second and rotate the pair on the next turn. Live has all four.
        let quarter = if self.state.config.mode == MatchMode::Live {
            beat % 4
        } else {
            ((self.state.turn.turn % 4) as u16 + beat / 4 + 2 * (beat % 2)) % 4
        };
        (width / 4) * quarter + offset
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
        let Some(props) = self.storm_props() else {
            return;
        };
        let live = self.state.config.mode == MatchMode::Live;
        if !live
            && (self.stands
                || self.state.turn.world >= crate::WORLD_TICKS_PER_TURN
                || self.match_decided())
        {
            return;
        }
        if age < Self::STORM_WARNING {
            return;
        }
        let elapsed = age - Self::STORM_WARNING;
        let band = elapsed / Self::STORM_BAND;
        let within = elapsed % Self::STORM_BAND;
        if within == 0
            && (live || self.state.turn.done.count_ones() == 1)
            && age <= Self::STORM_HEAT
        {
            self.stats.storm_cue = Some(match band {
                0 | 3 => StormCue::Acid,
                1 | 4 => StormCue::Oil,
                2 | 5 => StormCue::Embers,
                _ => StormCue::Highest,
            });
        }
        if age >= Self::STORM_HEAT {
            // The burn reaches through a shield or sealed roof. The blast can
            // throw the target higher, or cut a way down to shelter.
            let strike = if live { age % 60 == 59 } else { within == 90 };
            if strike && let Some(i) = self.exposed() {
                let a = &mut self.state.artificers[i];
                let p = a.centre();
                let loss = a.max_hp.div_ceil(props.lethal_hits.max(1)).min(a.hp);
                status::deal(a, loss, DamageKind::Burn, DamageCause::Storm, None, out);
                self.ember_impact(
                    props,
                    out,
                    p.x.clamp(0, i32::from(self.state.w.saturating_sub(1))) as u16,
                    p.y.clamp(0, i32::from(self.state.h.saturating_sub(1))) as u16,
                );
            }
            return;
        }
        let phase = band % 3;
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return;
        }
        let interval = props
            .rain_period
            .saturating_sub(if band < 3 { 0 } else { 3 })
            .max(6);
        if within.is_multiple_of(if live {
            interval
        } else {
            interval.saturating_mul(2)
        }) {
            let key = ca::tick_key(
                self.state.seed,
                u32::from(elapsed),
                0x534b_5921 ^ (u64::from(self.state.turn.turn) << 32),
            );
            let mat = match phase {
                0 => props.acid,
                1 => props.oil,
                _ => props.ember,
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
                        self.weather_cell(x, y, mat);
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
            self.stats.storm_cue = Some(StormCue::Lightning);
            let sky = self.sky(x);
            for y in sky..floor {
                if self.state.cells[self.idx(x, y)].mat == MatId::AIR {
                    self.weather_cell(x, y, props.current)
                }
            }
            for a in &mut self.state.artificers {
                let p = a.centre();
                if a.standing()
                    && p.x.abs_diff(i32::from(x)) <= u32::from(props.bolt_radius)
                    && p.y <= i32::from(floor) + 6
                {
                    status::hurt(
                        &self.tables,
                        a,
                        props.bolt_damage,
                        DamageKind::Shock,
                        DamageCause::Storm,
                        None,
                        out,
                    );
                }
            }
            // A bolt sets the neighbouring fuel alight without erasing the struck pool.
            if floor > sky {
                self.weather_cell(x, floor - 1, props.fire)
            }
        } else {
            self.ember_impact(props, out, x, floor);
        }
    }

    fn weather_cell(&mut self, x: u16, y: u16, mat: MatId) {
        if self.tables.mat(mat).is_none() || mat == MatId::AIR {
            return;
        }
        let key = ca::tick_key(self.state.seed, self.state.tick, 0x0050_4149_4E54);
        let mut drop = self.new_cell(mat, ca::cell_rng(key, x, y));
        drop.flags.insert(crate::CellFlags::STORM);
        self.put(x, y, drop);
    }

    // At most one direct strike, on this world tick. A queued explosion
    // could be deferred past the end of the turn and land during aim.
    fn ember_impact(&mut self, p: StormProps, out: &mut Vec<SimEvent>, x: u16, y: u16) {
        self.stats.storm_cue = Some(StormCue::Meteor);
        let tables = self.tables.clone();
        if let Some(cont) = self.explode(&tables, x, y, p.meteor, 130, NO_SEAT, out) {
            self.enqueue(cont)
        }
        self.blast_actors(
            (x, y),
            p.meteor,
            130,
            p.meteor_power,
            130,
            (0, 1),
            NO_SEAT,
            ca::BlastSource::Storm,
            &mut super::actors::ReactionShoves::default(),
            out,
        );
    }
}

#[cfg(test)]
pub(super) fn test_barrage(sim: &mut Sim) {
    sim.state.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
    sim.state.turn.sudden_death = true;
    use crate::tables::{CalamityProps, StormProps};
    let mat = crate::MatId(1);
    std::sync::Arc::make_mut(&mut sim.tables)
        .calamities
        .push(CalamityProps::AlchemicalStorm(StormProps {
            acid: mat,
            oil: mat,
            ember: mat,
            current: mat,
            fire: mat,
            meteor: 0,
            live_seconds: [60; 3],
            crown_seconds: [42; 3],
            bolt_radius: 14,
            bolt_damage: 42,
            rain_period: 9,
            meteor_power: 150,
            lethal_hits: 3,
        }));
}

//! Persistent spell effects share the gas clock, rollback state and sleep rule.
//! No projectile or queued effect is kept alive to hold a field open.

use super::{GAS_N, GAS_W, GasField, SALT_GAS};
use crate::sim::Sim;
use crate::sim::ca::{cell_rng, tick_key};
use crate::sim::spell::{Node, VORTEX_MAX_RADIUS, VORTEX_MAX_STRENGTH};
use crate::sim::stamp::{StampRule, StampShape};
use crate::{GasSpecies, MatId, Phase, Px, RestoreError, Tables, TurnPhase};
use serde::{Deserialize, Serialize};

const MAX_ANCHORS: usize = 16;
const MAX_DURATION: u16 = 10;
const TICKS_PER_TURN: u16 = 300;
const ERUPTION_INTERVAL: u8 = 90;
const MAX_CONTACTS: usize = 32;
const CONTACT_CADENCE: u32 = 6;
const MAX_CONTACT_POWER: u8 = 130;

/// The dominant gas carries its contact effect as it rolls around cover.
/// An enhanced cast also sustains a pool at its origin. Carrying that reserve
/// downstream would multiply it, so only the contact effect travels.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(in crate::sim) struct Infusion {
    species: Option<GasSpecies>,
    deposit: Option<MatId>,
    erode: bool,
    hold: u16,
}

impl Infusion {
    fn travels(self) -> bool {
        self.deposit.is_some() || self.erode
    }

    fn density(self, g: &GasField, i: usize) -> u16 {
        match self.species {
            Some(GasSpecies::Miasma) => g.miasma[i],
            Some(GasSpecies::Ether) => g.ether[i],
            Some(GasSpecies::Brine) => g.brine[i],
            Some(GasSpecies::Steam) => g.steam[i],
            None => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct Anchor {
    at: Px,
    radius: u16,
    strength: u16,
    volcano: bool,
    by: u8,
    left: u16,
    total: u16,
    eruption: u8,
}

#[derive(Default, Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(in crate::sim) struct Phenomena {
    /// Empty until a cloud with special properties is emitted.
    pub(super) clouds: Vec<Infusion>,
    anchors: Vec<Anchor>,
}

impl Phenomena {
    pub(super) fn anchored(&self) -> bool {
        !self.anchors.is_empty()
    }

    pub(in crate::sim) fn validate(
        &self,
        tables: &Tables,
        w: u16,
        h: u16,
    ) -> Result<(), RestoreError> {
        if self.anchors.len() > MAX_ANCHORS
            || self.anchors.iter().any(|a| {
                !(0..i32::from(w)).contains(&a.at.x)
                    || !(0..i32::from(h)).contains(&a.at.y)
                    || (a.by != super::NO_SEAT && usize::from(a.by) >= super::MAX_SEATS)
                    || a.left == 0
                    || a.left > a.total
                    || a.total > TICKS_PER_TURN * MAX_DURATION
                    || a.eruption >= ERUPTION_INTERVAL
                    || a.radius > VORTEX_MAX_RADIUS
                    || a.strength > VORTEX_MAX_STRENGTH
            })
            || (!self.clouds.is_empty() && self.clouds.len() != GAS_N)
            || self.clouds.iter().any(|c| {
                c.hold > MAX_DURATION * TICKS_PER_TURN
                    || c.deposit
                        .is_some_and(|m| m == MatId::AIR || tables.mat(m).is_none())
            })
        {
            return Err(RestoreError::Malformed);
        }
        Ok(())
    }
}

impl GasField {
    /// Refresh only gas still present at the original nozzle or burst. Ignition,
    /// condensation, electrical boiling and new walls can consume the source.
    pub(super) fn sustain(&mut self, advance: bool) {
        for (i, c) in self.effects.clouds.iter_mut().enumerate() {
            if c.hold == 0 {
                continue;
            }
            let d = match c.species {
                Some(GasSpecies::Miasma) => &mut self.miasma[i],
                Some(GasSpecies::Brine) => &mut self.brine[i],
                Some(GasSpecies::Ether) => &mut self.ether[i],
                Some(GasSpecies::Steam) => &mut self.steam[i],
                None => continue,
            };
            if self.solid[i] != 0 || self.flame[i] > 200 || *d == 0 {
                *c = Infusion::default();
                continue;
            }
            if advance {
                c.hold -= 1;
            }
            // Modest trickle, below direct steam damage. The natural flow can
            // still overwhelm the source or carry the charge around a corner.
            *d = (*d).max(820);
        }
    }

    /// Copy a contact rune from the dominant upstream cell, independently of
    /// attribution (a spark may change kill credit without changing material).
    pub(super) fn advect_infusion(&mut self, i: usize, src: usize) {
        if self.effects.clouds.is_empty() {
            return;
        }
        let local = self.effects.clouds[i];
        if local.hold > 0 {
            return;
        }
        let upstream = self.effects.clouds[src];
        let here = local.density(self, i);
        if upstream.travels() && self.solid[src] == 0 && upstream.density(self, src) > here {
            self.cloud_tmp[i] = Infusion {
                hold: 0,
                ..upstream
            };
        } else if here == 0 || !local.travels() {
            self.cloud_tmp[i] = Infusion::default();
        }
    }
}

impl Sim {
    fn field_duration(&self, percentage: u16) -> u16 {
        let turns = (percentage / 100).clamp(1, MAX_DURATION);
        if self.state.turn.phase == TurnPhase::Sandbox {
            turns * TICKS_PER_TURN
        } else {
            turns
        }
    }

    pub(in crate::sim) fn cloud_effect(&self, n: &Node) -> Infusion {
        let Some((species, _, _)) = n.gas_emit else {
            return Infusion::default();
        };
        if n.duration <= 100 && !n.erode && n.deposit.is_none() {
            return Infusion::default();
        }
        Infusion {
            species: Some(species),
            deposit: n.deposit,
            erode: n.erode,
            hold: if n.duration <= 100 {
                0
            } else if self.state.turn.phase == TurnPhase::Sandbox {
                self.field_duration(n.duration) - TICKS_PER_TURN
            } else {
                // Pay for whole *following* turns, plus the partial cast turn.
                self.field_duration(n.duration)
            },
        }
    }

    pub(in crate::sim) fn emit_spell_gas(&mut self, n: &Node, (x, y): (i32, i32), by: u8) {
        if let Some((species, amount, radius)) = n.gas_emit {
            self.emit_cloud(species, x, y, radius, amount, (by, self.cloud_effect(n)));
        }
    }

    pub(in crate::sim) fn anchor_phenomenon(&mut self, n: &Node, x: i32, y: i32, by: u8) {
        if (!n.volcano && n.vortex_radius == 0) || self.cell_mat(x, y).is_none() {
            return;
        }
        let total = self.field_duration(n.duration);
        let anchor = Anchor {
            at: Px { x, y },
            radius: n.vortex_radius,
            strength: n.vortex_strength,
            volcano: n.volcano,
            by,
            left: total,
            total,
            eruption: 0,
        };
        let anchors = &mut self.ensure_gas().effects.anchors;
        if anchors.len() >= MAX_ANCHORS {
            anchors.remove(0);
        }
        anchors.push(anchor);
        if n.volcano {
            self.raise_cone(x, y);
        }
    }

    /// Read-only markers for the arena and workshop, in oldest-first order.
    /// Returns centre, vortex radius (0 if absent), volcanic vent, remaining
    /// and total lifetime in the same units (turns or live ticks).
    pub fn active_phenomena(&self) -> impl Iterator<Item = crate::view::Phenomenon> + '_ {
        self.state.gas.iter().flat_map(|g| {
            g.effects.anchors.iter().map(|a| crate::view::Phenomenon {
                at: a.at,
                vortex_radius: a.radius,
                volcano: a.volcano,
                left: a.left,
                total: a.total,
                tick: self.state.tick,
            })
        })
    }

    pub(in crate::sim) fn anchored_vortexes(&self) -> impl Iterator<Item = (Px, u16, u16)> + '_ {
        self.state.gas.iter().flat_map(|g| {
            g.effects
                .anchors
                .iter()
                .filter(|a| a.radius > 0 && a.strength > 0)
                .map(|a| (a.at, a.radius, a.strength))
        })
    }

    fn raise_cone(&mut self, x: i32, y: i32) {
        let Some(id) = self.tables.materials.iter().position(|m| m.name == "Stone") else {
            return;
        };
        let rule = StampRule::Fill {
            mat: MatId(id as u8),
            caster_team: None,
        };
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 6);
        // Leave a five-pixel open chimney down the centre.
        for dx in 3..=23 {
            for sx in [x - dx, x + dx] {
                self.stamp(
                    StampShape::Column {
                        x0: sx,
                        x1: sx,
                        y_top: y - (23 - dx) * 2 / 3,
                        y_bot: y + 2,
                    },
                    rule,
                    key,
                );
            }
        }
    }

    fn erupt(&mut self, a: Anchor, lava: MatId) {
        let Px { x, y } = a.at;
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 7);
        if lava != MatId::AIR {
            let rule = StampRule::Fill {
                mat: lava,
                caster_team: None,
            };
            // A central molten vent and an arc of descending droplets.
            self.stamp(
                StampShape::Column {
                    x0: x - 2,
                    x1: x + 2,
                    y_top: y - 17,
                    y_bot: y,
                },
                rule,
                key,
            );
            for i in 0..9 {
                let noise = cell_rng(key, x as u16, y as u16 + i);
                let dx = (noise % 51) as i32 - 25;
                let top = y - 27 - ((noise >> 8) % 20) as i32 + dx * dx / 50;
                self.stamp(
                    StampShape::Disc {
                        cx: x + dx,
                        cy: top,
                        r: 1,
                    },
                    rule,
                    key,
                );
            }
        }
        self.gas_impulse_radial(x, y - 17, 3, 450, 1200, 1800, a.by);
    }

    /// One contact per sampled ray, limited globally. Only touch the first
    /// surface exposed to the cloud. No ray continues through a wall.
    fn gas_contacts(&self, g: &GasField) -> Vec<(u16, u16, StampRule)> {
        let tick = self.state.tick;
        let mut changes = Vec::new();
        if g.effects.clouds.is_empty() || !tick.is_multiple_of(CONTACT_CADENCE) {
            return changes;
        }
        let (w, h) = self.size();
        let stride = usize::from(GAS_W);
        let key = tick_key(self.state.seed, tick, SALT_GAS ^ 8);
        let start = (key % GAS_N as u64) as usize;
        for offset in 0..GAS_N {
            let i = (start + offset) % GAS_N;
            let c = g.effects.clouds[i];
            if !c.travels() || c.density(g, i) < 170 || g.solid[i] != 0 {
                continue;
            }
            let (cx, cy) = GasField::gas_to_world(i % stride, i / stride, w, h);
            let jitter = cell_rng(key, cx as u16, cy as u16);
            for (dx, dy, span, side) in [
                (0, 1, h / super::GAS_H, w / super::GAS_W),
                (0, -1, h / super::GAS_H, w / super::GAS_W),
                (1, 0, w / super::GAS_W, h / super::GAS_H),
                (-1, 0, w / super::GAS_W, h / super::GAS_H),
            ] {
                let cross = (jitter % u64::from(side.max(1))) as i32 - i32::from(side / 2);
                let (x, y) = (cx + dy * cross, cy + dx * cross);
                if self.cell_mat(x, y) != Some(MatId::AIR) {
                    continue;
                }
                for dist in 1..=i32::from(span.max(1)) + 1 {
                    let (sx, sy) = (x + dx * dist, y + dy * dist);
                    let Some(m) = self.cell_mat(sx, sy) else {
                        break;
                    };
                    if m == MatId::AIR || matches!(self.info(m).phase, Phase::Gas | Phase::Energy) {
                        continue;
                    }
                    if c.erode {
                        changes.push((
                            sx as u16,
                            sy as u16,
                            StampRule::Erase {
                                power: MAX_CONTACT_POWER,
                            },
                        ));
                    }
                    if let Some(mat) = c.deposit
                        && changes.len() < MAX_CONTACTS
                        && self.cell_mat(sx - dx, sy - dy) == Some(MatId::AIR)
                    {
                        changes.push((
                            (sx - dx) as u16,
                            (sy - dy) as u16,
                            StampRule::Fill {
                                mat,
                                caster_team: None,
                            },
                        ));
                    }
                    break;
                }
                if changes.len() >= MAX_CONTACTS {
                    return changes;
                }
            }
        }
        changes
    }

    pub(super) fn step_phenomena(&mut self, lava: MatId) {
        let turn = &self.state.turn;
        let advance = turn.phase == TurnPhase::Sandbox
            || turn.phase == TurnPhase::TurnIntro && turn.ticks_in_phase == 0;
        let Some(g) = self.state.gas.as_ref() else {
            return;
        };
        let changes = self.gas_contacts(g);
        let g = self.state.gas.as_mut().expect("active gas field");
        g.sustain(advance);
        let mut erupt = Vec::new();
        g.effects.anchors.retain_mut(|a| {
            if advance {
                a.left = a.left.saturating_sub(1);
            }
            if a.volcano && a.left > 0 {
                if a.eruption == 0 {
                    erupt.push(*a);
                }
                a.eruption = (a.eruption + 1) % ERUPTION_INTERVAL;
            }
            a.left != 0
        });
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 9);
        for (x, y, rule) in changes {
            self.apply_stamp_cell(x, y, rule, 0, key);
        }
        for a in erupt {
            self.erupt(a, lava);
        }
    }
}

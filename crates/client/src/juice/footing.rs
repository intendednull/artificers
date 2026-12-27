//! The world waits while you aim. The hazard at your feet wakes up with a step.
//! Only a visual cue: HP loss always comes from the actual damage events.
use super::*;
use crate::damage::SIGNS;
use sim::{ARTIFICER_H, ARTIFICER_W, Cell, CellFlags, GasSnapshot, Tables};

#[derive(Default)]
pub(super) struct Footing {
    previous: Option<(u64, u32, ArtificerId, Px)>,
    last_step: u32,
    direction: i32,
}

fn contact(t: &Tables, cells: &[Cell], size: (u16, u16), gas: Option<&GasSnapshot>, p: Px) -> u8 {
    let mut kinds = 0;
    let mut touch = |mat| {
        if let Some(hit) = t.mat(mat).and_then(|m| m.contact_damage)
            && hit.per_tick > 0
        {
            kinds |= kind_bit(hit.kind);
        }
    };
    // Same contact area as contact_artificers: body and row under the boots.
    let left = p.x - i32::from(ARTIFICER_W) / 2;
    let head = p.y - i32::from(ARTIFICER_H) / 2;
    let (w, h) = (i32::from(size.0), i32::from(size.1));
    for y in head.max(0)..=(head + i32::from(ARTIFICER_H)).min(h - 1) {
        for x in left.max(0)..(left + i32::from(ARTIFICER_W)).min(w) {
            let Some(c) = cells.get((y * w + x) as usize) else {
                continue;
            };
            touch(c.mat);
            if c.flags.contains(CellFlags::BURNING) {
                touch(t.flags.burning_as);
            }
            if c.flags.contains(CellFlags::CHARGED) {
                touch(t.flags.charged_as);
            }
        }
    }
    let Some(g) = gas else { return kinds };
    // Fire touches any of three samples. Steam touches the centre, and
    // heavy clouds the centre and feet. Use the same thresholds as cloud_harm.
    let sample = |y: i32| {
        let col = (p.x * i32::from(g.w) / w.max(1)).clamp(0, i32::from(g.w) - 1);
        let row = (y * i32::from(g.h) / h.max(1)).clamp(0, i32::from(g.h) - 1);
        (row * i32::from(g.w) + col) as usize
    };
    let mid = sample(p.y);
    let foot = sample(head + i32::from(ARTIFICER_H) - 1);
    if g.steam[mid] >= 1100 || [sample(head), mid, foot].iter().any(|&i| g.flame[i] >= 900) {
        kinds |= kind_bit(DamageKind::Burn);
    }
    for i in [mid, foot] {
        if g.brine[i] >= 900 {
            let element = sim::MatId(g.flavor[i]);
            let kind = if element == t.flags.charged_as {
                DamageKind::Shock
            } else if t.reactions.field.form(element).is_some_and(|f| f.corrosive) {
                DamageKind::Corrode
            } else {
                DamageKind::Choke
            };
            kinds |= kind_bit(kind);
        }
    }
    kinds
}

pub(super) fn aiming(actors: &Actors) -> Option<(&ArtificerView, sim::TurnView)> {
    let t = actors.turn?;
    let a = actors.active()?;
    (t.phase == TurnPhase::Action
        && !t.cast_this_turn
        && a.alive
        && a.hp > 0
        && a.seat.is_some()
        && a.seat == actors.local_seat
        && Some(a.id) == t.active_artificer)
        .then_some((a, t))
}

fn scale(ppc: f32) -> i32 {
    (2. / ppc.max(1.)).round().max(1.) as i32
}

/// Bottom of the marker in screen pixels from the actor centre.
pub(super) fn clearance(ppc: f32) -> f32 {
    (f32::from(ARTIFICER_H) * 0.5 + 1. + 10. * scale(ppc) as f32) * ppc
}

impl Footing {
    fn step(&mut self, generation: u64, turn: u32, tick: u32, id: ArtificerId, p: Px) -> i32 {
        let previous = self.previous.replace((generation, turn, id, p));
        if let Some((g, t, who, before)) = previous
            && (g, t, who) == (generation, turn, id)
        {
            if before != p {
                self.direction = if p.x < before.x { -1 } else { 1 };
                self.last_step = tick;
            }
            // Bridge sub-pixel steps, but never wake up on input against a wall.
            if tick.wrapping_sub(self.last_step) < 4 {
                return self.direction;
            }
        }
        self.direction = 0;
        0
    }

    pub fn draw(
        &mut self,
        actors: &Actors,
        source: &WorldSource,
        t: &Tables,
        gas: Option<&GasSnapshot>,
        ppc: f32,
        mut rect: impl FnMut(i32, i32, i32, i32, [u8; 3]),
    ) {
        let Some((a, turn)) =
            aiming(actors).filter(|_| source.world_stands() && !source.full_tide())
        else {
            self.previous = None;
            return;
        };
        let dir = self.step(
            actors.match_generation,
            turn.turn,
            turn.ticks_in_phase,
            a.id,
            a.pos,
        );
        let mask = contact(t, source.cells(), source.size(), gas, a.pos);
        if mask == 0 {
            return;
        }
        let scale = scale(ppc);
        let width = mask.count_ones() as i32 * 8 + if dir == 0 { 9 } else { 1 };
        let left = a.pos.x - width * scale / 2;
        let top = a.pos.y + i32::from(ARTIFICER_H) / 2 + 1;
        let mut paint =
            |x, y, w, h, c| rect(left + x * scale, top + y * scale, w * scale, h * scale, c);
        let ink = [10, 15, 24];
        paint(0, 1, width, 9, ink);
        let mut x = 1;
        for sign in SIGNS.into_iter().filter(|s| mask & kind_bit(s.kind) != 0) {
            sign.pixels(|dx, dy, [r, g, b, _]| {
                paint(x + dx as i32, 2 + dy as i32, 1, 1, [r, g, b])
            });
            if dir != 0 {
                paint(x, 0, 7, 1, sign.rgb);
                // A broken wake trails the soles, in the same ink as the sign.
                for k in 0..3 {
                    let dx = if dir > 0 {
                        -3 - k * 3
                    } else {
                        width + 1 + k * 3
                    };
                    paint(dx, 1 + (x - 1) / 2 + k, 2, 1, sign.rgb);
                }
            }
            x += 8;
        }
        if dir == 0 {
            let bronze = [196, 154, 84];
            paint(1, 0, width / 2 - 2, 1, bronze);
            paint(width / 2 + 1, 0, width / 2 - 2, 1, bronze);
            // Same two ivory strokes as a paused fuse.
            for dx in [1, 4] {
                paint(x + dx, 3, 2, 5, [255, 235, 189]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn footing_follows_contact_not_the_material_name() {
        let data = GameData::load().unwrap();
        let t = &data.tables;
        let mut cells = vec![Cell::AIR; 32 * 32];
        let p = Px { x: 16, y: 16 };
        for (i, m) in t.materials.iter().enumerate() {
            cells[23 * 32 + 12].mat = sim::MatId(i as u8);
            assert_eq!(
                contact(t, &cells, (32, 32), None, p),
                m.contact_damage.map_or(0, |d| kind_bit(d.kind)),
                "{}",
                m.name
            );
        }
        cells[23 * 32 + 12] = Cell::AIR;
        cells[24 * 32 + 16].mat = t.flags.charged_as;
        assert_eq!(contact(t, &cells, (32, 32), None, p), 0);
        cells[16 * 32 + 19].flags = CellFlags::BURNING | CellFlags::CHARGED;
        assert_eq!(
            contact(t, &cells, (32, 32), None, p),
            kind_bit(DamageKind::Burn) | kind_bit(DamageKind::Shock)
        );
    }
    #[test]
    fn footing_only_for_the_active_local_player_while_aiming() {
        let t = GameData::load().unwrap().tables;
        let init = sim::MatchInit::duel(43, &t);
        let sim = sim::Sim::new(t, &init).unwrap();
        let mut actors = Actors::default();
        actors.artificers = sim.artificers();
        actors.active = Some(0);
        actors.local_seat = actors.artificers[0].seat;
        let mut turn = sim.turn();
        turn.phase = TurnPhase::Action;
        turn.active_artificer = Some(actors.artificers[0].id);
        actors.turn = Some(turn);
        assert!(aiming(&actors).is_some());
        actors.local_seat = actors.artificers[1].seat;
        assert!(aiming(&actors).is_none());
        actors.local_seat = None;
        assert!(aiming(&actors).is_none());
        actors.local_seat = actors.artificers[0].seat;
        for phase in [
            TurnPhase::Sandbox,
            TurnPhase::Retreat,
            TurnPhase::Chaos,
            TurnPhase::TurnIntro,
        ] {
            turn.phase = phase;
            actors.turn = Some(turn);
            assert!(aiming(&actors).is_none());
        }
    }

    #[test]
    fn footing_samples_fire_at_the_head_and_heavy_mist_at_the_feet() {
        let data = GameData::load().unwrap();
        let t = &data.tables;
        let mut sim = sim::Sim::new(t.clone(), &sim::MatchInit::duel(43, t)).unwrap();
        sim.set_gas_demo(true);
        let mut g = sim.gas_snapshot().unwrap();
        let size = (g.w, g.h);
        let p = Px { x: 20, y: 15 };
        let head = 8 * usize::from(g.w) + 20;
        let foot = 21 * usize::from(g.w) + 20;
        g.flame[head] = 1000;
        g.brine[foot] = 1000;
        for (name, kind) in [
            ("Acid", DamageKind::Corrode),
            ("Slime", DamageKind::Choke),
            ("Electricity", DamageKind::Shock),
        ] {
            g.flavor[foot] = data.mat(name).0;
            assert_eq!(
                contact(t, &[], size, Some(&g), p),
                kind_bit(DamageKind::Burn) | kind_bit(kind)
            );
        }
        g.flame[head] = 0;
        g.brine[foot] = 0;
        g.steam[head] = 2000;
        assert_eq!(contact(t, &[], size, Some(&g), p), 0);
    }

    #[test]
    fn footing_stops_and_resets_at_handoff() {
        let mut f = Footing::default();
        let at = Px { x: 20, y: 10 };
        let id = ArtificerId(2);
        assert_eq!(f.step(1, 2, 6, id, at), 0);
        assert_eq!(f.step(1, 2, 7, id, at), 0);
        assert_eq!(f.step(1, 2, 8, id, Px { x: 19, ..at }), -1);
        assert_eq!(f.step(1, 2, 9, id, at), 1);
        assert_eq!(f.step(1, 2, 13, id, at), 0);
        assert_eq!(f.step(1, 3, 0, id, Px { x: 30, ..at }), 0);
    }
}

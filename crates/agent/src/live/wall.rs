//! A short screen during a genuine gap between shots. Only consider a
//! simple solid Brush, never a triggered payload or an altered stroke.
use super::*;
use sim::{MatId, Phase, Stroke};

const OFFSET: i32 = 22;
const HEIGHT: i32 = 24;
const WAIT: u16 = 60;

#[derive(Clone, Copy, Debug)]
pub(super) struct Cover {
    x: i32,
    y: i32,
    until: u32,
}

impl Cover {
    pub fn shields(self, sim: &Sim, me: &ArtificerView) -> bool {
        sim.tick_count() < self.until
            && me.grounded
            && !sim.turn().sudden_death
            && world::blocks(sim, self.x, self.y)
    }
}

pub(super) fn radius(t: &sim::Tables, rail: &[sim::ModuleRef], shot: &ShotParams) -> Option<i32> {
    if shot.has_trigger
        || shot.copies != 1
        || rail.iter().skip(1).any(|r| {
            !matches!(
                t.modules.get(usize::from(r.module)).map(|m| m.id.as_str()),
                Some("range_up" | "size_up" | "cooldown_up")
            )
        })
    {
        return None;
    }
    let mat = t.mat(shot.material?)?;
    if mat.phase != Phase::Solid || mat.contact_damage.is_some() || shot.width > 8 {
        return None;
    }
    Some(i32::from(shot.width))
}

pub(super) fn plan(
    sim: &Sim,
    deck: &Deck,
    me: &ArtificerView,
    foe: &ArtificerView,
    actors: &[ArtificerView],
) -> Option<(Act, Cover)> {
    if !me.grounded || sim.turn().sudden_death {
        return None;
    }
    let (cd, _, recovery) = sim.live_cooldowns(me.id)?;
    let next = cd
        .iter()
        .zip(&deck.shots)
        .filter_map(|(&wait, shot)| shot.as_ref().map(|_| wait))
        .min()?;
    if recovery != 0 || next < WAIT {
        return None;
    }
    let (slot, r) = deck
        .brushes
        .iter()
        .enumerate()
        .find_map(|(i, &r)| (cd[i] == 0).then_some((i as u8, r?)))?;
    // An idle rival doesn't need protection. Require evidence of a
    // recent cast rather than screening the player we came looking for.
    let (enemy_cd, _, _) = sim.live_cooldowns(foe.id)?;
    if enemy_cd.iter().all(|&cd| cd == 0) {
        return None;
    }
    let (dx, dy) = (foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
    let dir = dx.signum();
    if dx.abs() < 70
        || world::dist(dx, dy) > 220
        || world::line_of_sight(sim, me.pos, foe.pos).is_some()
        || !room_beside(sim, me, -dir)
        || matches!(world::danger(sim, me), Some(world::Danger::Hot { .. }))
    {
        return None;
    }
    let x = me.pos.x + dir * OFFSET;
    let feet = world::feet(me).y;
    // A firm base near foot height. A screen over an abyss would be a
    // floating platform, and a screen on a high step might block an exit.
    let floor = (feet - 3..=feet + 5).find(|&y| world::blocks(sim, x, y))?;
    let footing = world::mat_at(sim, x, floor)?;
    if world::dangerous(sim, footing) || sim.tables().mat(footing)?.phase != Phase::Solid {
        return None;
    }
    let bottom = floor - 1;
    let top = bottom - HEIGHT;
    let ray = me.pos.y + dy * OFFSET / dx.abs();
    if !(top..=bottom).contains(&ray) || top < r {
        return None;
    }
    if actors.iter().any(|a| {
        a.alive
            && (a.pos.x - x).abs() <= r + world::W / 2 + 2
            && (top - r - world::H / 2..=bottom + r + world::H / 2).contains(&a.pos.y)
    }) {
        return None;
    }
    if !(x - r..=x + r)
        .all(|col| (top - r..=bottom).all(|y| world::mat_at(sim, col, y) == Some(MatId::AIR)))
    {
        return None;
    }
    let points = [(x as u16, bottom as u16), (x as u16, top as u16)];
    let stroke = Stroke::from_slice(&points)?;
    let plan = sim.plan_stroke(me.id, slot, &stroke).ok()?;
    let cover = Cover {
        x,
        y: bottom - 4,
        until: sim.tick_count().saturating_add(u32::from(WAIT)),
    };
    (!plan.truncated && plan.waypoints == points)
        .then_some((Act::CastStroke { slot, stroke }, cover))
}

//! What the editor may ask about a compiled spell. Nothing here changes a cast, and the simulation never calls it.
use super::super::actors::{MAX_SPEED, WALK};
use super::*;

/// How fast a hit from the side sends a standing player sideways at best, in pixels per second: the strongest
/// stage, all of its rays together. A blast counts where a shot touches the player, a slanted or distant one
/// throws less. How high and how far the player flies differs from hit to hit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Throw {
    pub speed: u16,
    /// As fast as the rules let anybody fly sideways. More Force still adds height and helps slanted hits.
    pub limit: bool,
    /// It is a bolt, which throws a Wet player half again as fast (`Sim::arc`).
    pub bolt: bool,
}

const fn per_second(v: Fx) -> u16 {
    (v * crate::TICKS_PER_SECOND as i32 / 256) as u16
}

/// The throw of every plain Ball.
pub const PLAIN_THROW: u16 = per_second(HIT_IMPULSE);
/// Walking on dry ground, for comparison.
pub const WALK_SPEED: u16 = per_second(WALK);

/// `None` if no stage pushes in one hit. Fields and the wind of a plume push over time and are left out.
pub fn throw(t: &Tables, rail: &[ModuleRef]) -> Option<Throw> {
    let nodes = compile(t, rail, crate::spellbook::high_damage_cap(t, rail))?;
    let bolt =
        |n: &Node| n.kind == DeliveryKind::Arc || n.kind == DeliveryKind::Drill && n.lightning;
    let (fastest, bolt) = nodes.iter().map(|n| (sideways(t, n), bolt(n))).max()?;
    (fastest > 0).then(|| Throw {
        speed: per_second(fastest.min(i64::from(MAX_SPEED)) as Fx),
        limit: fastest >= i64::from(MAX_SPEED),
        bolt,
    })
}

fn sideways(t: &Tables, n: &Node) -> i64 {
    let scaled = |v: Fx| i64::from(v) * i64::from(n.impulse_pct) / 100;
    let blast = n.blast.and_then(|b| t.blasts.get(usize::from(b)));
    if n.gas_emit.is_some() && n.kind == DeliveryKind::Brush {
        // The wind of a plume is stronger than the bolt or blast at its end.
        return 0;
    }
    let direct = match n.kind {
        // `Sim::arc`
        DeliveryKind::Arc => scaled(ARC_IMPULSE),
        DeliveryKind::Drill if n.lightning => scaled(ARC_IMPULSE),
        DeliveryKind::Drill => scaled(n.impulse),
        // A waiting mine lies still, and only a shot in flight has a direction to push in.
        DeliveryKind::Bolt | DeliveryKind::Lob | DeliveryKind::Flask if blast.is_none() => {
            scaled(HIT_IMPULSE)
        }
        _ => 0,
    };
    // `Sim::blast_actors`, going off where the shot touches the side of the player.
    let burst = blast.map_or(0, |b| {
        let ball = if n.ball {
            i64::from(ball_radius_hundredths(n.size_pct) / 100)
        } else {
            0
        };
        let (reach, near) = (
            i64::from(n.blast_reach(b)),
            i64::from(ARTIFICER_W / 2) + ball + 1,
        );
        if near < reach {
            scaled(b.impulse) * ((reach - near) * 3 + reach) / (reach * 4)
        } else {
            0
        }
    });
    direct.max(burst) * i64::from(n.share.max(1))
}

/// Drops every order that casts exactly what `source` or an earlier one casts, for the same price and wait.
pub fn keep_different_casts(t: &Tables, source: &[ModuleRef], orders: &mut Vec<crate::SpellRef>) {
    let read = |rail: &[ModuleRef]| {
        (
            compile(t, rail, crate::spellbook::high_damage_cap(t, rail)),
            crate::spell_points(t, rail),
            crate::spell_cooldown_ticks(t, rail),
        )
    };
    let mut seen = vec![read(source)];
    orders.retain(|s| {
        let cast = read(&s.0);
        let new = !seen.contains(&cast);
        if new {
            seen.push(cast);
        }
        new
    });
}

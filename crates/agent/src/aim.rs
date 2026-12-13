//! Aim preview (tech §5.3, CD §5.2). The sim owns the trajectory (`Sim::preview_shot`, Fable's
//! ruling; A3 shares it with the tick pipeline). This module decides how much of it a caller sees
//! and summarises spells for the observation and the bots.
//!
//! - The HUD arc and an LLM's `preview` see [`HUD_TICKS`] (0.6 s), a human's view.
//! - Bots (and E2's `solve`) may look further, up to the sim's clamp of 600 ticks.

use sim::tables::{DeliveryKind, ModuleKind, StatMod};
use sim::{
    Angle, ArtificerId, Fx, ModuleRef, PreviewHit, Px, RejectReason, ShotPreview, Sim, Tables,
};

/// The HUD arc: 0.6 s at 60 Hz (CD §5.2).
pub const HUD_TICKS: u16 = 36;

/// The human-visible arc of a cast: `Sim::preview_shot` with [`HUD_TICKS`].
pub fn hud_arc(
    sim: &Sim,
    artificer: ArtificerId,
    slot: u8,
    aim: Angle,
    power: u8,
    out: &mut ShotPreview,
) -> Result<(), RejectReason> {
    sim.preview_shot(artificer, slot, aim, power, HUD_TICKS, out)
}

/// Where a previewed shot takes effect: its impact, unless it left the map.
pub fn landing(p: &ShotPreview) -> Option<Px> {
    p.impact
        .filter(|i| i.hit != PreviewHit::OutOfBounds)
        .map(|i| i.at)
}

/// Base stats of a spell's first delivery after the stat modifiers before it, for the
/// observation's spell summary and the bots' first-pass damage estimate. Not a trajectory: ask
/// `Sim::preview_shot` for that, or replay on a cloned sim for the full outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotParams {
    /// Delivery module index.
    pub module: u8,
    pub kind: DeliveryKind,
    /// Full-power launch speed from the module table, Fx/tick (0 when the module has none).
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub damage: u16,
    /// The largest blast the spell can set off: the delivery's own or a later module's (a
    /// trigger payload). Index into `Tables::blasts`.
    pub blast: Option<u8>,
    /// Real crater radius of the spell's largest blast, after `CraterPct` modifiers and the sim's
    /// crater cap (computed by `sim::spell_blast_radius`, the same source the sim uses).
    pub blast_radius: Option<u16>,
    pub copies: u8,
}

impl ShotParams {
    /// `None` when the spell has no delivery module (the sim rejects such a cast as `BadSpell`).
    pub fn of_spell(t: &Tables, spell: &[ModuleRef]) -> Option<ShotParams> {
        let (mut dmg_pct, mut grav_pct, mut copies) = (100u32, 100u32, 1u8);
        let blast = spell
            .iter()
            .filter_map(|r| t.modules.get(usize::from(r.module)))
            .filter_map(|m| m.stats.blast)
            .max_by_key(|&b| (t.blasts.get(usize::from(b)).map_or(0, |b| b.damage), b));
        let blast_radius = sim::spell_blast_radius(t, spell);
        for mref in spell {
            let m = t.modules.get(usize::from(mref.module))?;
            for md in &m.mods {
                match *md {
                    StatMod::Copies(n) => copies = n.clamp(1, 5),
                    StatMod::DamagePct(p) => dmg_pct = dmg_pct.saturating_mul(u32::from(p)) / 100,
                    StatMod::GravityPct(p) => {
                        grav_pct = grav_pct.saturating_mul(u32::from(p)) / 100
                    }
                    _ => {}
                }
            }
            if let ModuleKind::Delivery(kind) = m.kind {
                let s = m.stats;
                let pct =
                    |v: u32, p: u32| u16::try_from(v.saturating_mul(p) / 100).unwrap_or(u16::MAX);
                return Some(ShotParams {
                    module: mref.module,
                    kind,
                    speed: s.speed,
                    gravity_pct: pct(u32::from(s.gravity_pct), grav_pct),
                    wind_pct: s.wind_pct,
                    damage: pct(u32::from(s.damage), dmg_pct),
                    blast,
                    blast_radius,
                    copies,
                });
            }
        }
        None
    }
}

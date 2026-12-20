//! Aim preview (tech §5.3, CD §5.2). The sim owns the trajectory (`Sim::preview_shot`, Fable's
//! ruling; A3 shares it with the tick pipeline). This module decides how much of it a caller sees
//! and summarises spells for the observation and the bots.
//!
//! - The HUD arc and an LLM's `preview` see [`HUD_TICKS`] (0.6 s), a human's view.
//! - Bots (and E2's `solve`) may look further, up to the sim's clamp of 600 ticks.

use sim::tables::{DeliveryKind, ModuleKind};
use sim::{
    Angle, ArtificerId, Fx, MatId, ModuleRef, PreviewHit, Px, RejectReason, ShotPreview, Sim,
    Tables,
};

/// Whether this spell earns Ultimate power, independent of its storage position.
pub fn is_ultimate(t: &Tables, book: &sim::Spellbook, slot: u8) -> bool {
    book.slot(slot)
        .is_some_and(|(spell, _)| sim::is_ultimate(sim::spell_weight(t, &spell.0)))
}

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

/// Base stats of a spell's first delivery after its modifiers, for the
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
    /// Reach, length or radius of the first delivery (`range + phase_step` for Paint).
    pub range: u16,
    /// Width, thickness or brush radius of the first delivery (after `CraterPct` for Paint/Drill).
    pub width: u16,
    /// Ink or cell count after `CellsPct` (capped at `STROKE_MAX_INK` for Paint).
    pub cells: u16,
    /// Bound material on the first delivery, if any.
    pub material: Option<MatId>,
    /// Whether the spell has a trigger + payload stage after the first delivery.
    pub has_trigger: bool,
}

impl ShotParams {
    /// `None` when the spell has no delivery module (the sim rejects such a cast as `BadSpell`).
    pub fn of_spell(t: &Tables, spell: &[ModuleRef]) -> Option<ShotParams> {
        let (root, stats, copies, has_trigger) = sim::opening_shot(t, spell)?;
        let ModuleKind::Delivery(kind) = t.modules.get(usize::from(root.module))?.kind else {
            return None;
        };
        let first = spell.iter().position(|r| r.module == root.module);
        let mine = t.modules[usize::from(root.module)].id == "ball"
            && spell
                .iter()
                .zip(sim::rune_targets(t, spell))
                .any(|(r, target)| {
                    target.is_some()
                        && target.map(usize::from) == first
                        && t.modules
                            .get(usize::from(r.module))
                            .is_some_and(|m| m.id == "proximity")
                });
        let kind = if mine { DeliveryKind::Mine } else { kind };
        Some(ShotParams {
            module: root.module,
            kind,
            speed: stats.speed,
            gravity_pct: stats.gravity_pct,
            wind_pct: stats.wind_pct,
            damage: stats.damage,
            blast: stats.blast,
            blast_radius: sim::spell_blast_radius(t, spell),
            copies,
            range: stats.range,
            width: stats.width,
            cells: stats.cells,
            material: root.material,
            has_trigger,
        })
    }
}

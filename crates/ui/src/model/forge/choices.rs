//! A second tap edits an existing choice. A trigger opens another emission,
//! so changing a later gas never replaces the carrier's element or its fan.
use super::*;

fn fork(t: &sim::Tables, r: &ModuleRef) -> bool {
    t.modules.get(usize::from(r.module)).is_some_and(is_fork)
}

/// A split at the end of On Bounce acts on an existing projectile, in
/// addition to any opening fan. Preserve both choices independently.
fn split(t: &sim::Tables, rail: &[ModuleRef], i: usize) -> bool {
    i > 0
        && rail::id(t, &rail[i - 1]) == "on_bounce"
        && !rail[i + 1..].iter().any(|r| {
            t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
        })
}

/// A terminal On Bounce + Fan is a complete expression. Further
/// modifier taps belong on its carrier. Explicit drag positions stay literal.
pub(super) fn before_split(
    t: &sim::Tables,
    rail: &[ModuleRef],
    m: &sim::tables::ModuleProps,
) -> Option<usize> {
    let i = rail.len().checked_sub(2)?;
    (m.kind == ModuleKind::Modifier
        && !is_fork(m)
        && rail::id(t, &rail[i]) == "on_bounce"
        && fork(t, &rail[i + 1]))
    .then_some(i)
}

pub(super) fn replaced_fork(t: &sim::Tables, rail: &[ModuleRef], i: usize) -> bool {
    if !fork(t, &rail[i]) || split(t, rail, i) {
        return false;
    }
    for r in &rail[i + 1..] {
        let Some(m) = t.modules.get(usize::from(r.module)) else {
            return false;
        };
        if is_fork(m) {
            return true;
        }
        if m.kind != ModuleKind::Modifier {
            return false;
        }
    }
    false
}

/// The append destination on a tap. Use the compiler's current owners and
/// keep independent trigger stages separate, even for repeated emitters.
pub(super) fn replacement(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    m: &sim::tables::ModuleProps,
) -> Option<usize> {
    let key = workshop_card_id(&m.id);
    if key != "element" && variants::group(&m.id).is_none() {
        return None;
    }
    let rail = &rail[..before_split(t, rail, m).unwrap_or(rail.len())];
    let last = rail.len().checked_sub(1)?;
    let same = |r: &ModuleRef| workshop_card_id(rail::id(t, r)) == key;
    if same(&rail[last]) {
        return Some(last);
    }
    let owner = rail.iter().rposition(|r| {
        t.modules
            .get(usize::from(r.module))
            .is_some_and(|p| matches!(p.kind, ModuleKind::Delivery(_)))
    });
    if let Some(trigger) = rail.iter().rposition(|r| {
        t.modules
            .get(usize::from(r.module))
            .is_some_and(|p| matches!(p.kind, ModuleKind::Trigger(_)))
    }) && owner.is_none_or(|i| trigger > i)
    {
        if same(&rail[trigger]) {
            return Some(trigger);
        }
        return (trigger + 1..rail.len()).rev().find(|&i| same(&rail[i]));
    }
    rail.iter().enumerate().rev().find_map(|(i, r)| {
        if targets.get(i).copied().flatten().map(usize::from) != owner {
            return None;
        }
        same(r).then_some(i)
    })
}

impl UiModel {
    /// Context for the dedicated Element menu. The selected rune can
    /// precede its intended emitter while the user assembles a draft.
    pub fn element_picker(&self) -> Option<&str> {
        if self.screen != Screen::Spellcraft || self.forge.trial.is_some() {
            return None;
        }
        let raw = usize::from(self.forge.slot?);
        let rail = &self.book_on_rail().slot(self.forge.spell)?.0.0;
        if rail::id(&self.cat.tables, rail.get(raw)?) != "element" {
            return None;
        }
        let targets = sim::rune_targets(&self.cat.tables, rail);
        Some(
            targets
                .get(raw)
                .copied()
                .flatten()
                .and_then(|i| rail.get(usize::from(i)))
                .map_or("", |r| rail::id(&self.cat.tables, r)),
        )
    }

    /// The base selectors remain stored for removing Element later. Do
    /// not present a second live material selector when it has no effect.
    pub(super) fn replaces_material(
        &self,
        owner: usize,
        rail: &[ModuleRef],
        targets: &[Option<u8>],
    ) -> bool {
        let t = &self.cat.tables;
        let emitter = rail::id(t, &rail[owner]);
        let modifier = |key: &str| {
            rail.iter().zip(targets).rev().find_map(|(r, target)| {
                (*target == Some(owner as u8) && rail::id(t, r) == key).then_some(r)
            })
        };
        let element = modifier("element")
            .and_then(|r| r.material)
            .and_then(|id| t.mat(id));
        match emitter {
            "liquid" => element.is_some_and(|m| m.phase == sim::Phase::Liquid),
            "brush" => {
                modifier("create_terrain").is_some()
                    || element.is_some() && modifier("trail").is_none()
            }
            _ => false,
        }
    }
}

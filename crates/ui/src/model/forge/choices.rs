//! A second tap edits an existing choice. A trigger opens another emission,
//! so changing a later gas never replaces the carrier's element or its fan.
use super::*;

/// Additional modifiers target a finished bounce split's carrier. A
/// trailing Fuse also accepts a Duration tap before the trigger. Explicit
/// drag positions remain literal in both cases.
pub(super) fn before_split(
    t: &sim::Tables,
    rail: &[ModuleRef],
    m: &sim::tables::ModuleProps,
) -> Option<usize> {
    if m.kind != ModuleKind::Modifier || is_fork(m) {
        return None;
    }
    if m.id == "duration_up" && rail.last().is_some_and(|r| fuse::is_fuse(rail::id(t, r))) {
        return rail.len().checked_sub(1);
    }
    let i = rail
        .iter()
        .rposition(|r| !split::is_level(rail::id(t, r)))?;
    (i + 1 < rail.len() && rail::id(t, &rail[i]) == "on_bounce").then_some(i)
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

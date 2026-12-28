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

/// Where a tapped rune goes: behind the selected one, or at the end without a selection. A trigger or an
/// emitter goes behind everything that belongs to the selected rune's emitter, or it would cut that off.
pub(super) fn landing(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    slot: Option<u8>,
    kind: ModuleKind,
) -> usize {
    let groups = rail::groups(t, rail);
    let Some(k) = slot.and_then(|s| groups.iter().position(|g| g.contains(&usize::from(s)))) else {
        return rail.len();
    };
    let is = |i: usize, test: fn(&ModuleKind) -> bool| {
        let m = t.modules.get(usize::from(rail[i].module));
        m.is_some_and(|m| test(&m.kind))
    };
    let mut last = k;
    // The levels of a bounce split belong to its trigger.
    if rail::id(t, &rail[groups[k].start]) == "on_bounce"
        && (groups.get(k + 1)).is_some_and(|g| split::is_level(rail::id(t, &rail[g.start])))
    {
        last += 1;
    }
    if kind != ModuleKind::Modifier && !is(groups[k].start, |m| matches!(m, ModuleKind::Trigger(_)))
    {
        let owner = targets[groups[k].start];
        while let Some(g) = groups.get(last + 1)
            && is(g.start, |m| *m == ModuleKind::Modifier)
            && targets[g.start] == owner
        {
            last += 1;
        }
    }
    groups[last].end
}

/// The emitter that a modifier tapped at `end` changes: the last one before it, or the next one behind a trigger.
fn receiver(t: &sim::Tables, rail: &[ModuleRef], end: usize) -> Option<usize> {
    let kind = |i: usize| t.modules.get(usize::from(rail[i].module)).map(|m| m.kind);
    let before = (0..end)
        .rev()
        .find(|&i| !matches!(kind(i), Some(ModuleKind::Modifier)))?;
    match kind(before)? {
        ModuleKind::Delivery(_) => Some(before),
        _ => (end..rail.len()).find(|&i| matches!(kind(i), Some(ModuleKind::Delivery(_)))),
    }
}

/// The choice that a tap edits instead of adding a second one. Use the compiler's current owners and
/// keep independent trigger stages separate, even for repeated emitters.
pub(super) fn replacement(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    m: &sim::tables::ModuleProps,
    end: usize,
) -> Option<usize> {
    let key = workshop_card_id(&m.id);
    if key != "element" && variants::group(&m.id).is_none() {
        return None;
    }
    let same = |r: &ModuleRef| workshop_card_id(rail::id(t, r)) == key;
    if end < rail.len()
        && let Some(owner) = receiver(t, rail, end)
        && let Some(i) = (0..rail.len())
            .rev()
            .find(|&i| targets[i] == Some(owner as u8) && same(&rail[i]))
    {
        return Some(i);
    }
    let rail = &rail[..end];
    let rail = &rail[..before_split(t, rail, m).unwrap_or(rail.len())];
    let last = rail.len().checked_sub(1)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UiAction;

    fn names(m: &UiModel) -> Vec<String> {
        let nodes = m.view().nodes;
        let slot = |i| nodes.get(&ids::SLOT_CRAFT_RUNE.at(i)?).cloned();
        let filled = (0..).map_while(slot).filter(|n| n.label != "(empty)");
        filled.map(|n| n.label).collect()
    }
    fn tap(m: &mut UiModel, name: &str) {
        m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap()));
    }
    fn select(m: &mut UiModel, i: u16) {
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(i).unwrap()));
    }

    #[test]
    fn a_new_rune_lands_behind_the_selected_one() {
        let mut m = super::super::tests::workshop();
        for name in ["ball", "bounce", "gas"] {
            tap(&mut m, name);
        }
        assert_eq!(
            names(&m),
            ["Ball", "Bounce", "Gas"],
            "one after the other, as they are tapped"
        );
        // A modifier stands right behind the Ball. The trigger doesn't part the Ball from its Bounce.
        select(&mut m, 0);
        tap(&mut m, "explosive");
        assert_eq!(names(&m), ["Ball", "Explode", "Bounce", "Gas"]);
        select(&mut m, 0);
        tap(&mut m, "when_near");
        assert_eq!(names(&m), ["Ball", "Explode", "Bounce", "When Near", "Gas"]);
        // The end again, by the open place.
        select(&mut m, 5);
        tap(&mut m, "size_up");
        assert_eq!(names(&m).last().unwrap(), "Size");

        // Where the game chose the place itself, the next rune goes to the end as ever.
        let mut m = super::super::tests::workshop();
        for name in ["ball", "bounce", "on_bounce", "split", "size_up", "gas"] {
            tap(&mut m, name);
        }
        assert_eq!(
            names(&m),
            ["Ball", "Bounce", "Size", "On Bounce", "Split", "Gas"]
        );
    }

    #[test]
    fn a_choice_of_the_selected_emitter_is_edited_not_added_twice() {
        let mut m = super::super::tests::workshop();
        for name in ["ball", "bounce", "element", "on_impact", "gas"] {
            tap(&mut m, name);
        }
        select(&mut m, 0);
        tap(&mut m, "element");
        assert_eq!(names(&m), ["Ball", "Bounce", "Element", "On Impact", "Gas"]);
        // Behind the trigger it is the Gas that gets one.
        select(&mut m, 3);
        tap(&mut m, "element");
        assert_eq!(
            names(&m),
            ["Ball", "Bounce", "Element", "On Impact", "Element", "Gas"]
        );
        assert_eq!(m.element_picker(), Some("gas"));
    }

    #[test]
    fn cards_say_what_a_purchase_costs_and_does_to_the_wait() {
        let mut m = super::super::tests::workshop();
        let card = |m: &UiModel, name| {
            let id = ids::CARD_CRAFT_RUNE.named(name).unwrap();
            m.view().nodes[&id].tooltip.clone().unwrap().chips
        };
        assert!(
            !card(&m, "ball").iter().any(|c| c.starts_with('+')),
            "the first emitter"
        );
        tap(&mut m, "ball");
        assert!(
            card(&m, "gas").contains(&"+5 second emitter".to_owned()),
            "{:?}",
            card(&m, "gas")
        );
        assert!(card(&m, "explosive").contains(&"Then every 2nd turn".to_owned()));
        assert!(!card(&m, "bounce").iter().any(|c| c.starts_with("Then")));
        for name in ["gas", "element"] {
            tap(&mut m, name);
        }
        let menu = m.rune_menu().unwrap();
        let lava = menu.options.iter().find(|o| o.key == "Lava").unwrap();
        assert!(lava.wait.starts_with("Then every "), "{:?}", lava.wait);
        let acid = menu.options.iter().find(|o| o.key == "Acid").unwrap();
        assert_eq!(acid.wait, "", "the current choice changes nothing");
    }

    #[test]
    fn an_untouched_codex_is_a_new_book() {
        let mut m = super::super::tests::workshop(); // clears a spell of the first Codex
        let tab = |m: &UiModel, i| {
            m.view().nodes[&ids::TAB_CRAFT_CUSTOM.at(i).unwrap()]
                .label
                .clone()
        };
        assert_eq!(
            [0, 1, 2].map(|i| tab(&m, i)),
            ["Codex 1", "New book", "New book"]
        );
        m.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(1).unwrap()));
        assert_eq!(tab(&m, 1), "New book", "a look changes nothing");
        let field = |m: &UiModel| {
            m.view().nodes[&ids::INPUT_CRAFT_BOOK_NAME.id()]
                .value
                .clone()
        };
        assert_eq!(field(&m).as_deref(), Some("New book"));
        tap(&mut m, "bounce");
        assert_eq!(tab(&m, 1), "Codex 2");
        assert_eq!(field(&m).as_deref(), Some("Codex 2"));
    }

    #[test]
    fn a_spell_with_one_piece_offers_the_examples_in_its_row() {
        let mut m = super::super::tests::workshop();
        let offer = ids::BTN_CRAFT_RAIL_COMBOS.id();
        assert!(
            !m.view().nodes.contains_key(&offer),
            "an empty spell needs an emitter first"
        );
        tap(&mut m, "ball");
        assert!(m.view().nodes.contains_key(&offer));
        tap(&mut m, "bounce");
        assert!(!m.view().nodes.contains_key(&offer));
        select(&mut m, 1);
        select(&mut m, 1);
        m.update(UiAction::Click(offer.clone()));
        assert!(m.forge.trial.is_some());
        assert!(
            !m.view().nodes.contains_key(&offer),
            "not beside the examples themselves"
        );
    }
}

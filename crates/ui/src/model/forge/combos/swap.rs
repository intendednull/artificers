//! A is a snapshot of the open shortcut, including unsaved changes. B is
//! always rebuilt from A. Neither preview has a handle in the player's codex.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Swap {
    targets: Vec<String>,
    target: usize,
    choices: Vec<Choice>,
    choice: usize,
    explanation: Option<String>,
}

#[derive(Clone, Debug)]
struct Choice {
    name: String,
    spell: SpellRef,
    total: u16,
    fits: bool,
}

fn name(t: &sim::Tables, r: &ModuleRef) -> String {
    let id = rail::id(t, r);
    let label = variant_name(id).map_or_else(|| rail::label(id), str::to_owned);
    let Some(mat) = r.material.and_then(|m| t.mat(m)) else {
        return label;
    };
    let material = crate::keywords::material_display(&mat.name);
    match id {
        "element" => material.to_owned(),
        "create_terrain" => format!("Create {material}"),
        _ => format!("{label} {material}"),
    }
}

fn same_role(a: ModuleKind, b: ModuleKind) -> bool {
    matches!(
        (a, b),
        (ModuleKind::Delivery(_), ModuleKind::Delivery(_))
            | (ModuleKind::Trigger(_), ModuleKind::Trigger(_))
            | (ModuleKind::Modifier, ModuleKind::Modifier)
    )
}

impl Swap {
    fn choices(
        t: &sim::Tables,
        draft: &Spellbook,
        slot: u8,
        original: &SpellRef,
        group: std::ops::Range<usize>,
    ) -> Vec<Choice> {
        let start = group.start;
        let old = original.0[start];
        let kind = t.modules[usize::from(old.module)].kind;
        let mut practice = practice_book(t);
        let mut proposed = draft.clone();
        let mut choices = Vec::new();
        for (index, m) in t.modules.iter().enumerate() {
            if !sim::workshop_rune(m) || !same_role(kind, m.kind) {
                continue;
            }
            let Ok(module) = u8::try_from(index) else {
                continue;
            };
            let materials = m
                .materials
                .iter()
                .copied()
                .map(Some)
                .chain(m.materials.is_empty().then_some(None));
            for material in materials {
                let r = ModuleRef { module, material };
                if r == old {
                    continue;
                }
                let mut spell = original.clone();
                if r.module == old.module {
                    // Repainting a terrain rune preserves its custom stencil.
                    spell.0[start] = r;
                } else {
                    // Levels and stencil rows belong to the one visible rune.
                    spell.0.splice(group.clone(), [r]);
                }
                if !sim::rune_activity(t, &spell.0)[start] {
                    continue;
                }
                *practice.slot_mut(slot).unwrap().0 = spell.clone();
                if sim::validate_spellbook(t, &practice).is_err() {
                    continue;
                }
                *proposed.slot_mut(slot).unwrap().0 = spell.clone();
                choices.push(Choice {
                    name: name(t, &r),
                    total: sim::book_points(t, &proposed),
                    fits: sim::validate_spellbook(t, &proposed).is_ok(),
                    spell,
                });
            }
        }
        // A different element is immediately visible on the starter's Trail.
        // Keep the many Create and Transmute colours together below the other
        // choices, so ordinary runes are still easy to find on short phones.
        let has = |key: &str| original.0.iter().any(|r| rail::id(t, r) == key);
        let trail = has("trail");
        // Ball can leave the very same wall as Line after a few frames.
        // Gas leaves the material in its wake, visible after the launch.
        let building_line = rail::id(t, &old) == "line" && has("create_terrain");
        choices.sort_by_key(|c| {
            let new = c.spell.0[start];
            let key = rail::id(t, &new);
            let related = new.module == old.module
                || (trail && key == "element")
                || (building_line && key == "gas");
            let many = new.material.is_some() && key != "element";
            (!related, many)
        });
        // Keep currently unaffordable swaps in the list for practice.
        if let Some(i) = choices.iter().position(|c| c.fits) {
            choices[..=i].rotate_right(1);
        }
        choices
    }

    pub(super) fn controls(&self, v: &mut View, t: &Trial) {
        let b = &self.choices[self.choice];
        if let Some(msg) = &self.explanation {
            v.error(ids::ERR_CRAFT_BUDGET, msg);
        }
        let button = |text: &str| UiNode::new(Role::Button, text);
        v.put(
            ids::BTN_COMBO_BACK,
            button("Put back").tip("Return to your original spell. [Esc]"),
        );
        v.put(
            ids::SELECT_COMBO_RUNE,
            UiNode::new(Role::Select, "Swap")
                .val(&self.targets[self.target])
                .tip("Which rune in your spell to replace for practice."),
        );
        v.put(
            ids::SELECT_COMBO_LESSON,
            UiNode::new(Role::Select, "For")
                .val(&b.name)
                .tip("Choose a replacement. Only B changes."),
        );
        v.put(
            ids::BTN_COMBO_PREV,
            button("Prev").on(self.choices.len() > 1),
        );
        v.put(
            ids::BTN_COMBO_NEXT,
            button("Next").on(self.choices.len() > 1),
        );
        v.put(
            ids::BTN_COMBO_USE,
            button("Keep B").on(b.fits).tip(if b.fits {
                "Put B in your draft. Undo before the next edit. [K]"
            } else {
                &t.display.rule
            }),
        );
    }
}

impl Trial {
    pub(super) fn swap(&self) -> Option<&Swap> {
        if let Source::Swap(s) = &self.source {
            Some(s)
        } else {
            None
        }
    }

    pub(super) fn step_swap(&mut self, t: &sim::Tables, slot: u8, by: isize) {
        let Source::Swap(s) = &mut self.source else {
            return;
        };
        s.choice = (s.choice as isize + by).rem_euclid(s.choices.len() as isize) as usize;
        s.explanation = None;
        let b = &s.choices[s.choice];
        self.spells[1].clone_from(&b.spell);
        self.display.recipes[1] = glyphs(t, &b.spell);
        self.display.result[1] = format!("Swap · {}", b.name);
        let max = sim::BOOK_MAX_PTS;
        self.display.rule = if b.total > max {
            format!(
                "Over by {} · Book {} / {max}",
                crate::fmt_pts(b.total - max),
                b.total
            )
        } else if !b.fits {
            "Fix the book before keeping B.".into()
        } else {
            format!("With B · Book {} / {max} pts", b.total)
        };
        self.show_side(slot, 1);
    }
}

impl UiModel {
    pub(in crate::model) fn swapping(&self) -> bool {
        self.forge.trial.as_ref().and_then(Trial::swap).is_some()
    }

    /// Keep the total above the cavern and explain the refusal below it.
    pub(in crate::model) fn explain_swap_cost(&mut self) {
        let Some(Trial {
            source: Source::Swap(s),
            ..
        }) = self.forge.trial.as_mut()
        else {
            return;
        };
        let total = s.choices[s.choice].total;
        let max = sim::BOOK_MAX_PTS;
        s.explanation = Some(if total > max {
            format!("Free {} to keep B", crate::fmt_pts(total - max))
        } else {
            "Put back, then fix the book.".into()
        });
        self.reject_derived(ids::ERR_CRAFT_BUDGET.id());
    }

    pub(in crate::model) fn cancel_swap(&mut self) {
        self.forge.trial = None;
        self.forge.testbox_readout = None;
    }

    pub(in crate::model::forge) fn begin_swap(&mut self, target: Option<usize>) -> Vec<UiEffect> {
        let t = &self.cat.tables;
        let slot = self.forge.spell;
        let draft = self.book_on_rail();
        let Some((original, _)) = draft.slot(slot) else {
            return Vec::new();
        };
        let groups = rail::groups(t, &original.0);
        if groups.is_empty() {
            return Vec::new();
        }
        let mut book = practice_book(t);
        *book.slot_mut(slot).unwrap().0 = original.clone();
        if sim::validate_spellbook(t, &book).is_err() {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Fix this spell before trying a swap.",
            );
            return Vec::new();
        }
        let first = target
            .or_else(|| {
                self.forge
                    .slot
                    .and_then(|s| groups.iter().position(|g| g.contains(&usize::from(s))))
            })
            .or_else(|| {
                groups.iter().position(|g| {
                    matches!(rail::id(t, &original.0[g.start]), "element" | "straight")
                })
            })
            .unwrap_or(0);
        let choices = Swap::choices(t, draft, slot, original, groups[first].clone());
        if choices.is_empty() {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "No playable swap here. Pick another rune.",
            );
            return Vec::new();
        }
        let targets = groups
            .iter()
            .enumerate()
            .map(|(i, g)| format!("{} · {}", i + 1, name(t, &original.0[g.start])))
            .collect();
        let title = draft.spell_names[usize::from(slot)].clone();
        let display = Combo {
            title: format!("Spell {} · Try swap", slot + 1),
            launch: (4, 90),
            personal: true,
            shared: false,
            rule: String::new(),
            recipes: [glyphs(t, original), Vec::new()],
            result: [
                format!("Yours · {}", name(t, &original.0[groups[first].start])),
                String::new(),
            ],
        };
        let mut trial = Trial {
            source: Source::Swap(Box::new(Swap {
                targets,
                target: first,
                choices,
                choice: 0,
                explanation: None,
            })),
            pick: 1,
            spells: [original.clone(), original.clone()],
            labels: [title.clone(), title],
            display,
            book,
        };
        trial.step_swap(t, slot, 0);
        self.forge.trial = Some(trial);
        self.forge.testbox_readout = None;
        vec![UiEffect::Testbox(TestboxOp::Retry)]
    }

    pub(in crate::model) fn swap_options(&self, id: &QaId) -> Vec<(String, bool)> {
        let Some(s) = self.forge.trial.as_ref().and_then(Trial::swap) else {
            return Vec::new();
        };
        if *id == ids::SELECT_COMBO_RUNE.id() {
            s.targets.iter().map(|v| (v.clone(), true)).collect()
        } else {
            s.choices.iter().map(|v| (v.name.clone(), true)).collect()
        }
    }

    pub(in crate::model) fn swap_select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        let Some(t) = self.forge.trial.as_mut() else {
            return Vec::new();
        };
        let Some(s) = t.swap() else { return Vec::new() };
        if *id == ids::SELECT_COMBO_RUNE.id() {
            let target = s.targets.iter().position(|n| n == option);
            return self.begin_swap(target);
        }
        if let Some(i) = s.choices.iter().position(|c| c.name == option) {
            t.step_swap(
                &self.cat.tables,
                self.forge.spell,
                i as isize - s.choice as isize,
            );
            self.forge.testbox_readout = None;
            return vec![UiEffect::Testbox(TestboxOp::Retry)];
        }
        Vec::new()
    }

    pub(in crate::model) fn swap_key(&self, key: &str) -> Option<QaId> {
        Some(
            match key {
                "ArrowLeft" => ids::BTN_COMBO_PREV,
                "ArrowRight" => ids::BTN_COMBO_NEXT,
                "KeyA" => ids::BTN_COMBO_A,
                "KeyB" => ids::BTN_COMBO_B,
                "KeyK" => ids::BTN_COMBO_USE,
                _ => return None,
            }
            .id(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{UiAction, ids::*};

    fn starter() -> UiModel {
        let mut m = super::super::super::tests::workshop();
        m.update(UiAction::Click(TAB_CRAFT_BOOK.at(0).unwrap()));
        m.update(UiAction::Click(TAB_CRAFT_SPELL.at(0).unwrap()));
        m
    }

    fn try_action(m: &mut UiModel, action: UiAction) {
        let out = m.update(action);
        assert!(
            out.iter().all(|e| matches!(e, UiEffect::Testbox(_))),
            "{out:?}"
        );
    }

    #[test]
    fn a_full_book_can_try_an_expensive_swap_but_cannot_keep_it() {
        let mut m = starter();
        let original = m.active_book();
        let saved = m.codex.clone();
        assert_eq!(sim::book_points(&m.cat.tables, &original), 100);
        try_action(&mut m, UiAction::Key("KeyS".into()));
        assert_eq!(
            m.view().nodes[&SELECT_COMBO_LESSON.id()].value.as_deref(),
            Some("Acid")
        );
        assert!(m.view().nodes[&BTN_COMBO_USE.id()].enabled);
        try_action(
            &mut m,
            UiAction::Select {
                id: SELECT_COMBO_LESSON.id(),
                option: "Bounce".into(),
            },
        );
        let alternate = m.active_book().slot(0).unwrap().0.clone();
        assert_ne!(&alternate, original.slot(0).unwrap().0);
        try_action(
            &mut m,
            UiAction::Select {
                id: SELECT_COMBO_LESSON.id(),
                option: "Explode".into(),
            },
        );
        assert!(
            m.view().nodes[&READOUT_COMBO_RULE.id()]
                .value
                .as_ref()
                .unwrap()
                .contains("Over by")
        );
        assert!(!m.view().nodes[&BTN_COMBO_USE.id()].enabled);
        for action in [
            UiAction::Click(BTN_COMBO_USE.id()),
            UiAction::Key("KeyK".into()),
        ] {
            try_action(&mut m, action);
            assert_eq!(m.last_rejection(), Some(&ERR_CRAFT_BUDGET.id()));
            assert_eq!(
                m.view().nodes[&ERR_CRAFT_BUDGET.id()].error_text.as_deref(),
                Some("Free 1 pt to keep B")
            );
            assert!(!m.view().nodes[&BTN_COMBO_USE.id()].enabled);
        }
        assert!(m.swapping());
        assert_eq!(m.book_on_rail(), &original);
        assert!(m.codex.same(&saved));
        try_action(&mut m, UiAction::Key("Escape".into()));
        assert_eq!(m.active_book(), original);
        assert!(!m.swapping());
    }

    #[test]
    fn comparison_keeps_b_even_after_firing_a_and_undo_restores_the_ready_made_entry() {
        let mut m = starter();
        let saved = m.codex.clone();
        let before = m.books_on_desk().clone();
        let original = m.active_book();
        try_action(&mut m, UiAction::Click(BTN_CRAFT_TRY_SWAP.id()));
        let mut want = original.clone();
        *want.slot_mut(0).unwrap().0 = m.active_book().slot(0).unwrap().0.clone();
        for key in ["KeyA", "KeyB", "ArrowRight", "ArrowLeft", "KeyA"] {
            try_action(&mut m, UiAction::Key(key.into()));
            assert!(m.books_on_desk().same(&before));
        }
        assert_eq!(m.active_book().slot(0), original.slot(0));
        try_action(&mut m, UiAction::Key("KeyK".into()));
        assert_eq!(m.active_book(), want);
        assert!(m.codex.same(&saved));
        assert_eq!(
            m.view().nodes[&BTN_CRAFT_CLEAR_SPELL.id()].label,
            "Undo swap"
        );
        try_action(&mut m, UiAction::Key("Ctrl+KeyZ".into()));
        assert!(m.books_on_desk().same(&before));
        assert!(m.books_on_desk().entries[0].handle.is_none());
    }

    #[test]
    fn a_screen_change_discards_the_swap_without_writing_anything() {
        let mut m = starter();
        let saved = m.codex.clone();
        let draft = m.active_book();
        try_action(&mut m, UiAction::Click(BTN_CRAFT_TRY_SWAP.id()));
        assert!(m.swapping());
        let out = m.update(UiAction::TrialEnded(sim::Outcome::Draw));
        assert!(!m.swapping());
        assert_eq!(m.active_book(), draft);
        assert!(m.codex.same(&saved));
        assert!(!m.modals().contains(&Modal::ConfirmDiscard));
        assert!(!out.iter().any(|e| matches!(e, UiEffect::Storage(_))));
    }

    #[test]
    fn the_swap_picker_starts_from_the_original_each_time_and_preserves_the_previous_undo() {
        let mut m = starter();
        let original = m.active_book();
        try_action(&mut m, UiAction::Key("KeyS".into()));
        try_action(&mut m, UiAction::Key("KeyK".into()));
        let kept = m.active_book();
        try_action(&mut m, UiAction::Key("KeyS".into()));
        for (target, _) in m.options(&SELECT_COMBO_RUNE.id()) {
            try_action(
                &mut m,
                UiAction::Select {
                    id: SELECT_COMBO_RUNE.id(),
                    option: target,
                },
            );
            assert_eq!(&m.comparison_spells().unwrap()[0], kept.slot(0).unwrap().0);
            assert!(sim::validate_spellbook(&m.cat.tables, m.forge_preview().0).is_ok());
        }
        try_action(&mut m, UiAction::Key("Escape".into()));
        assert_eq!(m.active_book(), kept);
        try_action(&mut m, UiAction::Click(BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.active_book(), original);
    }

    #[test]
    fn a_trial_changes_only_the_selected_element_and_put_back_preserves_an_unsaved_edit() {
        let mut m = starter();
        let t = m.cat.tables.clone();
        let spell = content::starter::recipe(&t, 0, "gas element:Acid").unwrap();
        let book = m.edit_book();
        book.spells[0] = spell;
        book.spell_names[0] = "Veil".into();
        let draft = m.books_on_desk().clone();
        m.update(UiAction::Click(SLOT_CRAFT_RUNE.at(1).unwrap()));
        try_action(&mut m, UiAction::Click(BTN_CRAFT_TRY_SWAP.id()));
        try_action(
            &mut m,
            UiAction::Select {
                id: SELECT_COMBO_LESSON.id(),
                option: "Fire".into(),
            },
        );
        let trial = m.active_book();
        assert_eq!(
            trial.spells[0],
            content::starter::recipe(&t, 0, "gas element:Fire").unwrap()
        );
        assert_eq!(trial.spell_names[0], "Veil");
        try_action(&mut m, UiAction::Click(BTN_COMBO_BACK.id()));
        assert!(m.books_on_desk().same(&draft));
        assert!(m.modals().is_empty());
    }
}

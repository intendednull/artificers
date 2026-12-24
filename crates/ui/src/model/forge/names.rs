//! Spell names live with their shortcut. Keep automatic labels out of saved
//! books so that editing an emission updates the title in every view.
use super::*;
use crate::Catalog;

impl Catalog {
    /// The same name for the workshop, lobby, dock, match log and replay.
    pub fn display_spell_name(&self, book: &Spellbook, slot: u8) -> String {
        if let Some(label) = self.spell_name_at(book, slot) {
            return label.to_owned();
        }
        book.slot(slot).map_or_else(
            || format!("Spell {}", u16::from(slot) + 1),
            |(recipe, _)| Self::generated_spell_name(&self.tables, recipe),
        )
    }

    /// Describe the opening cast and its first release with whole words.
    /// Prefer the active material or movement to a small numerical upgrade.
    pub fn generated_spell_name(t: &sim::Tables, spell: &sim::SpellRef) -> String {
        let rail = &spell.0;
        if rail.is_empty() {
            return "Basic Ball".into();
        }
        let targets = sim::rune_targets(t, rail);
        let ctx = context::Context {
            t,
            rail,
            targets: &targets,
            active: sim::rune_activity(t, rail),
        };
        let mut emitters = rail.iter().enumerate().filter_map(|(i, r)| {
            let m = t.modules.get(usize::from(r.module))?;
            (ctx.active.get(i) == Some(&true) && matches!(m.kind, ModuleKind::Delivery(_)))
                .then_some(i)
        });
        let Some(first) = emitters.next() else {
            return "Unfinished spell".into();
        };
        let lead = phrase(&ctx, first);
        if let Some(second) = emitters.next() {
            let next = phrase(&ctx, second);
            let triggered = rail[first + 1..second].iter().enumerate().any(|(i, r)| {
                ctx.active[first + 1 + i]
                    && t.modules
                        .get(usize::from(r.module))
                        .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
            });
            let join = if triggered { " › " } else { " + " };
            for (a, b) in [
                (&lead.named, &next.named),
                (&lead.named, &next.base),
                (&lead.base, &next.named),
                (&lead.base, &next.base),
            ] {
                if fits(a, join, b) {
                    return format!("{a}{join}{b}");
                }
            }
        }
        lead.named
    }
}

fn fits(a: &str, join: &str, b: &str) -> bool {
    a.chars().count() + join.chars().count() + b.chars().count() <= BOOK_NAME_MAX
}

struct Phrase {
    base: String,
    named: String,
}

fn phrase(ctx: &context::Context<'_>, owner: usize) -> Phrase {
    let key = rail::id(ctx.t, &ctx.rail[owner]);
    let base = rail::label(key);
    let has = |id: &str| ctx.active_level(owner, id) > 0;
    let find = |ids: &[&str]| ids.iter().copied().find(|id| has(id)).map(rail::label);
    let material = |id: &str| has(id).then(|| ctx.material(owner, id)).flatten();
    let ink = material("element")
        .or_else(|| material("create_terrain"))
        .or_else(|| material("transmute"))
        .or_else(|| ctx.base_material(owner))
        .map(crate::keywords::material_display);
    let prefix = find(&["warp", "carry"])
        .or_else(|| ink.map(str::to_owned))
        .or_else(|| {
            find(&[
                "split",
                "split_ring",
                "sticky",
                "homing_drift",
                "phase_step",
                "boomerang",
                "bounce",
                "straight",
                "lob",
                "weightless",
            ])
        });
    let mut named = match prefix {
        Some(prefix) if !base.starts_with(&prefix) && fits(&prefix, " ", &base) => {
            format!("{prefix} {base}")
        }
        _ => base.clone(),
    };
    let effect = find(&[
        "dig",
        "shatter",
        "transmute",
        "explosive",
        "volcano",
        "trail",
    ])
    .or_else(|| {
        ["black_hole", "repulsion"]
            .into_iter()
            .find(|id| has(id))
            .and_then(variants::variant_name)
            .map(str::to_owned)
    })
    .or_else(|| {
        find(&[
            "power_up",
            "force_up",
            "size_up",
            "range_up",
            "duration_up",
            "cooldown_up",
        ])
    });
    if let Some(effect) = effect
        && fits(&named, " · ", &effect)
    {
        named.push_str(" · ");
        named.push_str(&effect);
    }
    Phrase { base, named }
}

pub(super) fn clean_label(text: &str) -> String {
    if Spellbook::display_name_ok(text) {
        return text.to_owned();
    }
    // Truncate long pastes without splitting an encoded scalar. Exclude
    // forbidden direction controls without discarding the rest of a name.
    text.chars()
        .filter(|&c| sim::init::display_char_ok(c))
        .take(BOOK_NAME_MAX)
        .collect()
}

/// Suffix the incoming book, including drafts of unsaved books. Reserve
/// space for the complete suffix before cutting the stem at a scalar boundary.
pub(super) fn import_label(name: &str, presets: &[Spellbook], customs: &[Spellbook]) -> String {
    let taken = |candidate: &str| {
        let lower = candidate.trim().to_lowercase();
        presets
            .iter()
            .chain(customs)
            .any(|b| b.name.trim().to_lowercase() == lower)
    };
    if !taken(name) {
        return name.to_owned();
    }
    let stem = name
        .trim_end()
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(s, n)| !s.is_empty() && n.parse::<usize>().is_ok_and(|n| n >= 2))
        .map_or(name, |(s, _)| s);
    let mut i = 2;
    loop {
        let suffix = format!(" ({i})");
        let head = stem
            .chars()
            .take(BOOK_NAME_MAX - suffix.len())
            .collect::<String>();
        let label = format!("{}{suffix}", head.trim_end());
        if !taken(&label) {
            return label;
        }
        i += 1;
    }
}

impl UiModel {
    pub(in crate::model) fn forge_rename_spell(&mut self, text: &str) {
        if !matches!(self.forge.sel, BookSel::Custom(_)) || self.forge.trial.is_some() {
            return;
        }
        let mut label = clean_label(text);
        if !Spellbook::display_name_ok(&label) {
            label.clear();
        }
        let index = usize::from(self.forge.spell);
        if self.book_on_rail().spell_names[index] != label {
            self.edit_book().spell_names[index] = label;
        }
    }

    pub(super) fn spell_title_editor(&self, book: &Spellbook, editable: bool) -> UiNode {
        let slot = self.forge.spell;
        let custom = &book.spell_names[usize::from(slot)];
        let help = if editable {
            "Name this spell with up to 20 characters. Clear the field to use an automatic name."
        } else {
            "Starter spell. Edit a recipe to make a copy and name it."
        };
        let title = self.cat.display_spell_name(book, slot);
        let mode = if !editable {
            "Starter"
        } else if custom.is_empty() {
            "Auto"
        } else {
            "Custom"
        };
        UiNode::new(Role::TextInput, format!("Spell {} · {mode}", slot + 1))
            .on(editable)
            .val(custom.clone())
            .tip_full(title, help, [mode], std::iter::empty::<&str>())
    }
}

/// Return only a real dormant ingredient. An advisory about an endpoint
/// or a hidden stamp row is not a defect on the tab.
pub(super) fn first_idle(t: &sim::Tables, rail: &[ModuleRef]) -> Option<String> {
    if !sim::uses_emitters(t, rail) {
        return None;
    }
    let targets = sim::rune_targets(t, rail);
    let ctx = context::Context {
        t,
        rail,
        targets: &targets,
        active: sim::rune_activity(t, rail),
    };
    rail.iter().enumerate().find_map(|(i, r)| {
        let reason = ctx.idle_reason(i)?;
        Some(format!("{} is idle. {reason}", rail::label(rail::id(t, r))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UiAction;

    fn type_name(m: &mut UiModel, text: &str) {
        m.update(UiAction::Type {
            id: ids::INPUT_CRAFT_SPELL_NAME.id(),
            text: text.into(),
        });
    }
    fn tap(m: &mut UiModel, key: &str) {
        m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(key).unwrap()));
    }
    fn click(m: &mut UiModel, id: QaId) {
        m.update(UiAction::Click(id));
    }

    #[test]
    fn names_are_short_and_describe_only_active_ingredients() {
        let m = super::super::tests::workshop();
        let t = &m.cat.tables;
        let name = |recipe| {
            Catalog::generated_spell_name(t, &content::starter::recipe(t, 0, recipe).unwrap())
        };
        for (recipe, title) in [
            ("ball element:Acid on_impact gas", "Acid Ball › Gas"),
            ("ball on_impact gas element:Acid", "Ball › Acid Gas"),
            ("ball warp", "Warp Ball"),
            ("line split split_ring dig", "Split Line · Dig"),
            ("line bounce on_expire gas element:Water", "Line"),
            ("gas element:Acid element:ArcaneFlux", "Arcane Flux Gas"),
            ("line create_terrain:Stone~818181818142423c", "Stone Line"),
            ("brush:BouncyShroom", "Bouncy Shroom Brush"),
            ("ball sticky bounce dig", "Sticky Ball"),
            ("ball homing_drift", "Seek Ball"),
            ("ball phase_step", "Blink Ball"),
            ("gas black_hole", "Gas · Pull"),
            ("line ball", "Line + Ball"),
            ("ball power_up power_up", "Ball · Power"),
        ] {
            assert_eq!(name(recipe), title, "{recipe}");
        }
        for recipe in [
            "ball element:Electricity on_impact brush:BouncyShroom",
            "gas element:ArcaneFlux on_expire line shatter",
            "ball split split split split on_impact liquid:Water",
        ] {
            let label = name(recipe);
            assert!(
                !label.is_empty() && !label.contains('_') && label.chars().count() <= BOOK_NAME_MAX,
                "{label}"
            );
        }
        assert_eq!(
            Catalog::generated_spell_name(t, &sim::SpellRef(vec![])),
            "Basic Ball"
        );
    }

    #[test]
    fn a_starter_keeps_authored_labels_without_renaming_unrelated_custom_spells() {
        let m = super::super::tests::workshop();
        let mut cat = (*m.cat).clone();
        for (b, names) in content::starter::books(&cat.tables).unwrap() {
            cat.spell_names
                .extend(b.spells.iter().chain(&b.ultimates).cloned().zip(names));
        }
        assert_eq!(cat.display_spell_name(&cat.presets[0], 1), "Stone Screen");
        assert_eq!(cat.display_spell_name(&cat.presets[3], 0), "Stone Brush");
        let mut user = cat.fresh_book(1);
        assert_eq!(cat.display_spell_name(&user, 3), "Stone Brush");
        assert!(cat.breach_hint(&user.spells[0], "Breach").is_none());
        assert!(
            cat.breach_hint(&cat.presets[3].spells[3], "Breach")
                .is_some()
        );
        user.spells[0] = content::starter::recipe(&cat.tables, 0, "ball element:Acid").unwrap();
        assert_eq!(cat.display_spell_name(&user, 0), "Acid Ball");
        let mut copy = cat.presets[0].clone();
        copy.name = "Handwritten".into();
        copy.spells[0] = user.spells[0].clone();
        assert_eq!(cat.display_spell_name(&copy, 0), "Acid Ball");
        assert_eq!(cat.display_spell_name(&copy, 1), "Stone Screen");
        copy.spell_names[1] = "Desk".into();
        assert_eq!(cat.display_spell_name(&copy, 1), "Desk");
    }

    /// A copy saves its recipes and no authored titles. When a ready-made book changes, the copy keeps both.
    #[test]
    fn a_copy_of_an_old_ready_made_book_keeps_its_recipes_and_its_titles() {
        let m = super::super::tests::workshop();
        let mut cat = (*m.cat).clone();
        for (b, names) in content::starter::books(&cat.tables).unwrap() {
            cat.spell_names
                .extend(b.spells.iter().chain(&b.ultimates).cloned().zip(names));
        }
        let without = cat.clone();
        let cat = cat.with_former_names().unwrap();
        let old = content::starter::former_books(&cat.tables).unwrap();
        assert!(old.len() >= 5);
        let titles = |cat: &Catalog, b: &Spellbook| -> Vec<String> {
            (0..7).map(|slot| cat.display_spell_name(b, slot)).collect()
        };
        for (book, names) in &old {
            let now = cat.presets.iter().find(|b| b.name == book.name).unwrap();
            assert!(
                book.name == now.name && book != now,
                "{} did not change",
                book.name
            );
            for name in [format!("{} (Custom)", book.name), "Mine".into()] {
                let mut copy = book.clone();
                copy.name = name;
                // As a browser saves and loads it.
                let bytes = proto::encode(&copy);
                let mut loaded: Spellbook = proto::decode(&bytes).unwrap();
                content::upgrade_workshop_book(&cat.tables, &mut loaded).unwrap();
                assert_eq!(loaded, copy, "the recipes stay as they were");
                assert_eq!(titles(&cat, &loaded), names.as_slice());
                assert_ne!(titles(&without, &loaded), names.as_slice());
                // An edited spell is nobody's old one.
                loaded.spells[0] =
                    content::starter::recipe(&cat.tables, 0, "ball warp explosive").unwrap();
                assert_eq!(titles(&cat, &loaded)[0], titles(&without, &loaded)[0]);
                assert_eq!(titles(&cat, &loaded)[1..], names[1..]);
            }
            // The books on offer are the new ones, and are still called what they were.
            assert_eq!(titles(&cat, now), names.as_slice());
        }
    }

    #[test]
    fn spell_names_are_edited_per_slot_and_empty_text_restores_auto() {
        let mut m = super::super::tests::workshop();
        let editor = ids::INPUT_CRAFT_SPELL_NAME.id();
        let tab = ids::TAB_CRAFT_SPELL.at(0).unwrap();
        let title = |m: &UiModel| {
            m.view().nodes[&editor]
                .tooltip
                .as_ref()
                .unwrap()
                .title
                .clone()
        };
        tap(&mut m, "ball");
        assert_eq!(title(&m), "Ball");
        type_name(&mut m, "Tide\r\n\u{202e}Pool");
        assert_eq!(title(&m), "TidePool");
        tap(&mut m, "warp");
        assert_eq!(
            m.view().nodes[&tab].tooltip.as_ref().unwrap().title,
            "TidePool"
        );
        click(&mut m, ids::TAB_CRAFT_SPELL.at(6).unwrap());
        assert_eq!(m.view().nodes[&editor].value.as_deref(), Some(""));
        let label = "é".repeat(20);
        type_name(&mut m, &format!("{label}overflow"));
        assert_eq!(title(&m), label);
        click(&mut m, tab);
        click(&mut m, ids::BTN_CRAFT_CLEAR_SPELL.id());
        click(&mut m, ids::BTN_CRAFT_CLEAR_SPELL.id());
        assert_eq!(title(&m), "TidePool");
        type_name(&mut m, "");
        assert_eq!(title(&m), "Warp Ball");
        click(&mut m, ids::BTN_CRAFT_SAVE_BACK.id());
        assert_eq!(m.custom_books()[0].spell_names[6], label);
        assert!(m.custom_books()[0].spell_names[0].is_empty());
        click(&mut m, ids::STATION_HUB_CRAFTING.id());
        click(&mut m, ids::TAB_CRAFT_PRESET.at(0).unwrap());
        assert!(!m.view().nodes[&editor].enabled);
        type_name(&mut m, "Secret");
        assert_ne!(title(&m), "Secret");
    }

    #[test]
    fn custom_title_is_shared_by_dock_and_tooltip_in_both_layouts() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = super::super::tests::workshop();
            m.set_layout(layout);
            tap(&mut m, "ball");
            type_name(&mut m, "Tidefall");
            click(&mut m, ids::BTN_CRAFT_SAVE_BACK.id());
            m.screen = Screen::Match { sandbox: true };
            let dock = &m.view().nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()];
            assert!(dock.label.ends_with("Tidefall"));
            assert_eq!(dock.tooltip.as_ref().unwrap().title, "Tidefall");
        }
    }

    #[test]
    fn spell_status_distinguishes_idle_and_invalid_and_follows_the_recipe() {
        let mut m = super::super::tests::workshop();
        let tab = ids::TAB_CRAFT_SPELL.at(0).unwrap();
        tap(&mut m, "bounce");
        let s = m.view();
        assert!(s.nodes[&tab].error_text.is_some());
        assert!(
            s.nodes[&tab]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .iter()
                .any(|c| c == "Invalid")
        );
        tap(&mut m, "line");
        click(&mut m, ids::TAB_CRAFT_SPELL.at(1).unwrap());
        let s = m.view();
        assert!(s.nodes[&tab].error_text.is_none());
        let tip = s.nodes[&tab].tooltip.as_ref().unwrap();
        assert_eq!(tip.title, "Line");
        assert!(tip.chips.iter().any(|c| c == "Idle") && tip.summary.contains("Ball"));
        click(&mut m, tab.clone());
        let slot = ids::SLOT_CRAFT_RUNE.at(0).unwrap();
        click(&mut m, slot.clone());
        click(&mut m, slot);
        assert!(
            !m.view().nodes[&tab]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .iter()
                .any(|c| c == "Idle")
        );
        tap(&mut m, "create_terrain");
        let t = m.cat.tables.clone();
        sim::set_terrain_stamp(&t, &mut m.edit_book().spells[0].0, 1, 1);
        assert!(first_idle(&t, &m.active_book().spells[0].0).is_none());
    }

    #[test]
    fn imported_names_reserve_space_for_suffixes_and_preserve_all_spell_titles() {
        let mut m = super::super::tests::workshop();
        let mut incoming = m.cat.fresh_book(0);
        incoming.name = "Ignis".into();
        incoming.spell_names[0] = "Homeward".into();
        incoming.spell_names[6] = "Tidefall".into();
        let code =
            content::encode_spellbook_doc_code(&content::SpellbookDoc::unpainted(incoming.clone()))
                .unwrap();
        assert!(code.starts_with("arb4."));
        m.forge_import(&code).unwrap();
        assert_eq!(m.active_book().name, "Ignis (2)");
        assert_eq!(m.active_book().spell_names, incoming.spell_names);
        click(&mut m, ids::TAB_CRAFT_CUSTOM.at(1).unwrap());
        m.forge_import(&code).unwrap();
        assert_eq!(m.active_book().name, "Ignis (3)");
        let long = "é".repeat(BOOK_NAME_MAX);
        incoming.name = long.clone();
        assert_eq!(
            import_label(&long, &[], &[incoming]),
            format!("{} (2)", "é".repeat(16))
        );
    }
}

//! Editor, shortcut captions and tips use the public vocabulary. The QA ids,
//! selection keys and recipe formats intentionally keep their stable keys.
use std::sync::Arc;
use ui::{Catalog, LayoutMode, Role, UiAction, UiModel, ids};

fn visible(value: &str) {
    assert!(!value.contains('_'), "raw key in {value:?}");
}

fn check_editor(model: &UiModel) {
    for node in model.view().nodes.values() {
        visible(&node.label);
        if node.role != Role::Select
            && let Some(value) = &node.value
        {
            visible(value);
        }
        if let Some(error) = &node.error_text {
            visible(error);
        }
        if let Some(tip) = &node.tooltip {
            visible(&tip.title);
            visible(&tip.summary);
            for detail in tip.chips.iter().chain(&tip.keywords) {
                visible(detail);
            }
        }
    }
    if let Some(menu) = model.rune_menu() {
        visible(&menu.title);
        for option in menu.options {
            visible(&option.label);
            visible(&option.effect);
            visible(&option.price);
        }
    }
}

#[test]
fn every_workshop_choice_has_player_facing_text() {
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = Arc::new(content::compile(&set).unwrap());
    let mut cat = Catalog::stub();
    cat.tables = tables.clone();
    cat.presets.clear();
    for (book, names) in content::starter::books(&tables).unwrap() {
        cat.spell_names.extend(
            book.spells
                .iter()
                .chain(&book.ultimates)
                .cloned()
                .zip(names),
        );
        cat.presets.push(book);
    }
    let cat = Arc::new(cat);
    for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
        let mut checked = 0;
        for rune in tables.modules.iter().filter(|m| ui::workshop_rune(m)) {
            let mut model = UiModel::new(cat.clone(), 7);
            model.set_layout(layout);
            model.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            model.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(0).unwrap()));
            let card = ui::workshop_card_id(&rune.id);
            model.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(card).unwrap()));
            if card != rune.id {
                check_editor(&model);
                model.update(UiAction::Select {
                    id: ids::SELECT_CRAFT_MAT_PARAM.id(),
                    option: rune.id.clone(),
                });
            }
            let (book, slot) = model.forge_preview();
            let spell = book.slot(slot).unwrap().0;
            assert!(
                spell
                    .0
                    .iter()
                    .any(|r| tables.modules[usize::from(r.module)].id == rune.id),
                "failed to exercise {}",
                rune.id
            );
            visible(&cat.display_spell_name(book, slot));
            check_editor(&model);
            checked += 1;
        }
        assert_eq!(checked, 41);
    }
}

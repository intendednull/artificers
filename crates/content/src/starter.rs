//! Canonical emitter recipes for new player books and scripted entrants.
//! Legacy RON loadouts remain addressable by the compatibility and replay tests.
use serde::Deserialize;
use sim::{ModuleRef, SpellRef, Spellbook, Tables};

#[derive(Deserialize)]
struct Lesson {
    name: String,
    swift: String,
    spells: [(String, String); sim::SLOTS],
}

type Named = (Spellbook, [String; sim::SLOTS]);

/// The five ready-made books, each worth the whole budget.
pub fn books(t: &Tables) -> Result<Vec<Named>, String> {
    read(t, include_str!("../../../content/workshop.json"))
}

/// Ready-made books as they were before a change to their recipes. A player's copy saves its recipes and
/// not the authored titles, so this list is how an old copy keeps its spell names. Nothing else reads
/// it: it never offers a book and never changes one. Add the old version here whenever a recipe changes.
pub fn former_books(t: &Tables) -> Result<Vec<Named>, String> {
    read(t, include_str!("../../../content/workshop-former.json"))
}

fn read(t: &Tables, json: &str) -> Result<Vec<Named>, String> {
    let lessons: Vec<Lesson> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    lessons
        .into_iter()
        .map(|lesson| {
            let mut book = t.default_spellbook.clone();
            book.name = lesson.name;
            book.swift = sim::UtilityId(
                t.utilities
                    .iter()
                    .position(|u| u.id == lesson.swift)
                    .ok_or("unknown Swift")? as u8,
            );
            for (slot, (_, text)) in lesson.spells.iter().enumerate() {
                *book.slot_mut(slot as u8).ok_or("missing shortcut")?.0 = recipe(t, slot, text)?;
            }
            sim::validate_spellbook(t, &book).map_err(|e| format!("{}: {e:?}", book.name))?;
            Ok((book, lesson.spells.map(|(name, _)| name)))
        })
        .collect()
}

/// Lower the small text format into the same typed recipe that drag-and-drop emits.
pub fn recipe(t: &Tables, slot: usize, recipe: &str) -> Result<SpellRef, String> {
    let mut spell = SpellRef(Vec::new());
    for token in recipe.split_whitespace() {
        let (rune, mask) = token
            .split_once('~')
            .map_or((token, None), |(r, bits)| (r, Some(bits)));
        let (id, material) = rune
            .split_once(':')
            .map_or((rune, None), |(id, m)| (id, Some(m)));
        let index = t
            .modules
            .iter()
            .position(|m| m.id == id && sim::workshop_rune(m))
            .ok_or_else(|| format!("spell {}: unavailable rune {id}", slot + 1))?;
        let m = &t.modules[index];
        let material = match material {
            None if m.materials.is_empty() => None,
            Some(name) => Some(
                *m.materials
                    .iter()
                    .find(|id| t.mat(**id).is_some_and(|a| a.name == name))
                    .ok_or_else(|| format!("spell {}: invalid binding {token}", slot + 1))?,
            ),
            _ => return Err(format!("spell {}: {id} requires a material", slot + 1)),
        };
        let pos = spell.0.len();
        spell.0.push(ModuleRef {
            module: index as u8,
            material,
        });
        if let Some(bits) = mask {
            if id != "create_terrain"
                || bits.len() != 16
                || pos + 9 > sim::SPELL_MAX_MODULES
                || !bits.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(format!("bad terrain mask {token}"));
            }
            let stamp = u64::from_str_radix(bits, 16)
                .ok()
                .filter(|&n| n != 0)
                .ok_or("empty terrain mask")?;
            sim::set_terrain_stamp(t, &mut spell.0, pos, stamp);
        }
    }
    Ok(spell)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// So a later change to a price or a rune can't quietly leave points over again.
    #[test]
    fn every_ready_made_book_spends_the_whole_budget_on_active_runes() {
        let t = crate::compile(&crate::load(&crate::builtin::files()).unwrap()).unwrap();
        for (book, names) in books(&t).unwrap() {
            let prices: Vec<_> = book
                .spells
                .iter()
                .chain(&book.ultimates)
                .zip(&names)
                .map(|(s, name)| {
                    let active = sim::rune_activity(&t, &s.0);
                    for (r, on) in s.0.iter().zip(active) {
                        let id = &t.modules[usize::from(r.module)].id;
                        assert!(on || id == "stamp_row", "{name}: {id} is Idle");
                    }
                    (name.as_str(), sim::spell_points(&t, &s.0))
                })
                .collect();
            assert_eq!(
                sim::book_points(&t, &book),
                sim::BOOK_MAX_PTS,
                "{}: {prices:?}",
                book.name
            );
        }
    }

    #[test]
    fn every_workshop_lesson_is_active_and_available_to_humans_and_bots() {
        let t = crate::compile(&crate::load(&crate::builtin::files()).unwrap()).unwrap();
        let catalog = books(&t).unwrap();
        assert_eq!(catalog.len(), 5);
        for (b, names) in catalog {
            for (s, label) in b.spells.iter().chain(&b.ultimates).zip(names) {
                let active = sim::rune_activity(&t, &s.0);
                for (i, r) in s.0.iter().enumerate() {
                    let m = &t.modules[usize::from(r.module)];
                    if m.id != "stamp_row" {
                        assert!(sim::workshop_rune(m) && active[i], "{label}: {}", m.id);
                    }
                }
            }
        }
        assert!(recipe(&t, 0, "gas miasma").is_err());
        assert!(recipe(&t, 0, "ball heavy_mortar").is_err());
        assert!(recipe(&t, 0, "ball element:Air").is_err());
    }
}

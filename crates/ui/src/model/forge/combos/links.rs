//! A short fragment for exactly one playable recipe. Version 2 adds the
//! selected slot's optional name as bounded hex UTF-8. It never includes the
//! book name, player identity, artwork, room or other slots.
//! Opening a link runs practice. Only Use changes an unsaved draft.
use super::*;

const PREFIX: &str = "#spell=1.";
const NAMED: &str = "#spell=2.";
const MAX_FRAGMENT: usize = 4096;
const MAX_PASTE: usize = 8192;
const INVALID_LINK: &str = "Cannot open this spell. Check the link or reload.";
const SESSION_BUSY: &str = "Open a spell link from Title or paste it in Spellcraft.";

fn name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn encode(t: &sim::Tables, spell: &SpellRef) -> Option<String> {
    if !(1..=SPELL_MAX_MODULES).contains(&spell.0.len()) {
        return None;
    }
    let mut code = String::from(PREFIX);
    for span in rail::ingredients(t, &spell.0) {
        let i = span.start;
        let rune = &spell.0[i];
        let m = t.modules.get(usize::from(rune.module))?;
        if !name(&m.id) {
            return None;
        }
        if i > 0 {
            code.push('.');
        }
        code.push_str(&m.id);
        if let Some(mat) = rune.material {
            let material = &t.mat(mat)?.name;
            if !name(material) {
                return None;
            }
            code.push('-');
            code.push_str(material);
        }
        if span.len() > 1 {
            code.push_str(&format!("~{:016x}", sim::terrain_stamp(t, &spell.0, i)));
        }
    }
    (decode(t, &code).as_ref() == Some(spell)).then_some(code)
}

fn decode(t: &sim::Tables, code: &str) -> Option<SpellRef> {
    if code.len() > MAX_FRAGMENT {
        return None;
    }
    let mut rail = Vec::with_capacity(SPELL_MAX_MODULES);
    for item in code.strip_prefix(PREFIX)?.split('.') {
        if rail.len() >= SPELL_MAX_MODULES {
            return None;
        }
        let (item, shape) = match item.split_once('~') {
            Some((key, mask))
                if key.starts_with("create_terrain-")
                    && mask.len() == 16
                    && mask.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                (key, Some(u64::from_str_radix(mask, 16).ok()?))
            }
            Some(_) => return None,
            None => (item, None),
        };
        let (id, material) = item
            .split_once('-')
            .map_or((item, None), |(id, m)| (id, Some(m)));
        if id == "stamp_row" || !name(id) || material.is_some_and(|s| !name(s)) {
            return None;
        }
        let index = t.modules.iter().position(|m| m.id == id)?;
        let module = &t.modules[index];
        let material = match material {
            Some(s) => Some(
                module
                    .materials
                    .iter()
                    .copied()
                    .find(|&m| t.mat(m).is_some_and(|p| p.name == s))?,
            ),
            None if module.materials.is_empty() => None,
            None => return None,
        };
        rail.push(ModuleRef {
            module: u8::try_from(index).ok()?,
            material,
        });
        if let Some(mask) = shape {
            let i = rail.len() - 1;
            sim::set_terrain_stamp(t, &mut rail, i, mask);
            if rail.len() != i + 9 {
                return None;
            }
        }
    }
    // Use the same semantic checks as a real cast, including the requirement
    // for a shot. An unrelated incomplete draft must not affect the verdict.
    let mut check = practice_book(t);
    check.spells[0] = SpellRef(rail);
    content::upgrade_workshop_book(t, &mut check).ok()?;
    check.spells.into_iter().next()
}

fn encode_shared(t: &sim::Tables, spell: &SpellRef, label: &str) -> Option<String> {
    let code = encode(t, spell)?;
    if label.is_empty() {
        return Some(code);
    }
    if !Spellbook::display_name_ok(label) {
        return None;
    }
    let mut result = String::from(NAMED);
    use std::fmt::Write;
    for byte in label.as_bytes() {
        write!(result, "{byte:02x}").ok()?;
    }
    result.push('.');
    result.push_str(code.strip_prefix(PREFIX)?);
    (result.len() <= MAX_FRAGMENT).then_some(result)
}

fn decode_shared(t: &sim::Tables, code: &str) -> Option<(SpellRef, String)> {
    if code.len() > MAX_FRAGMENT {
        return None;
    }
    let Some(named) = code.strip_prefix(NAMED) else {
        return Some((decode(t, code)?, String::new()));
    };
    let (hex, recipe) = named.split_once('.')?;
    if !hex.len().is_multiple_of(2)
        || hex.len() > Spellbook::NAME_MAX * 8
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    let label = String::from_utf8(bytes).ok()?;
    if !Spellbook::display_name_ok(&label) {
        return None;
    }
    Some((decode(t, &format!("{PREFIX}{recipe}"))?, label))
}

/// A paste is never followed as a URL. Read just the permitted fragment.
/// A short fragment also works by itself in native/offline play.
fn pasted(text: &str) -> Option<&str> {
    if text.len() > MAX_PASTE {
        return None;
    }
    let text = text.trim();
    let start = text.find('#')?;
    let (base, fragment) = text.split_at(start);
    if !base.is_empty() {
        let base = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))?;
        let host = base.strip_suffix('/').unwrap_or(base);
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".:-[]".contains(&b))
        {
            return None;
        }
    }
    (fragment.len() <= MAX_FRAGMENT
        && (fragment.starts_with(PREFIX) || fragment.starts_with(NAMED))
        && !fragment[1..].contains('#'))
    .then_some(fragment)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Incoming {
    pub book: usize,
    pub slot: u8,
    pub from_title: bool,
}

/// "Nightbird · Spell 3". A long name is cut so that the shortcut always shows.
/// Letters of a book's name beside a shortcut's number.
const NAME_LETTERS: usize = 12;

fn place(book: &str, slot: u8) -> String {
    place_in(book, slot, NAME_LETTERS)
}

/// "New book · Spell 1" with at most this many letters of the book's name, and without the book for none.
fn place_in(book: &str, slot: u8, letters: usize) -> String {
    if letters == 0 {
        return format!("Spell {}", slot + 1);
    }
    let mut name: String = book.chars().take(letters).collect();
    if book.chars().count() > letters {
        name.truncate(name.trim_end().len());
        name.push('…');
    }
    format!("{name} · Spell {}", slot + 1)
}

impl Trial {
    fn shared(
        t: &sim::Tables,
        shared: (SpellRef, String),
        destination: Incoming,
        local: &Spellbook,
        preview_slot: u8,
    ) -> Option<Self> {
        let mine = local.slot(destination.slot)?.0.clone();
        let spells = [shared.0, mine];
        let labels = [
            shared.1,
            local
                .spell_names
                .get(usize::from(destination.slot))?
                .clone(),
        ];
        // A shared lesson should show the same move as the lesson itself.
        // In particular, firing a Warp straight at the practice dummy
        // blocks the landing and misses the updraft. Links carry no aim,
        // so the first matching example supplies it for both rows.
        let launch = lessons(t)
            .iter()
            .find(|demo| (0..2).any(|i| demo.resolve(t, i).as_ref() == Some(&spells[0])))
            .map_or((4, 90), |demo| demo.launch);
        let mut book = practice_book(t);
        *book.slot_mut(preview_slot)?.0 = spells[0].clone();
        book.spell_names[usize::from(preview_slot)].clone_from(&labels[0]);
        let display = Combo {
            title: place(&local.name, destination.slot),
            rule: if labels[0].is_empty() {
                "A is shared. B is yours. Save to keep changes.".into()
            } else {
                format!("A · {}. B is yours. Save to keep changes.", labels[0])
            },
            launch,
            recipes: spells.each_ref().map(|s| glyphs(t, s)),
            result: [
                cadence(t, &spells[0]),
                if spells[1].0.is_empty() {
                    "Empty shortcut".to_owned()
                } else {
                    cadence(t, &spells[1])
                },
            ],
            personal: false,
            shared: true,
        };
        Some(Self {
            source: Source::Link(destination),
            pick: 0,
            spells,
            labels,
            book,
            display,
        })
    }

    pub(super) fn incoming(&self) -> Option<Incoming> {
        match self.source {
            Source::Link(dest) => Some(dest),
            _ => None,
        }
    }
}

impl UiModel {
    /// Where the chosen spell would go, with at most this many letters of the book's name.
    fn use_place(&self, t: &Trial, letters: usize) -> String {
        let (book, slot) = match t.incoming() {
            Some(dest) => (dest.book, dest.slot),
            None => (self.home_of(t), self.forge.spell),
        };
        place_in(&self.book_or_new(book).name, slot, letters)
    }

    fn use_label(&self, t: &Trial, letters: usize) -> String {
        if t.beside_saved() && t.pick == 1 {
            return "Keep editing B".to_owned();
        }
        let a = t.incoming().is_some() || t.pick == 0;
        format!(
            "Use {} in {}",
            if a { "A" } else { "B" },
            self.use_place(t, letters)
        )
    }

    /// The same place in the explanation, where the book's name has room.
    pub(super) fn full_use_place(&self, t: &Trial) -> String {
        self.use_place(t, NAME_LETTERS)
    }

    pub(super) fn shown_use_label(&self, t: &Trial) -> String {
        self.use_label(t, NAME_LETTERS - self.forge.use_short)
    }

    /// Shortens the name of the book on that button until `fits`, and then leaves it out. Three letters are the
    /// least that say anything.
    pub fn fit_use_label(&mut self, fits: impl Fn(&str) -> bool) {
        let Some(t) = &self.forge.trial else { return };
        if t.swap().is_some() {
            return;
        }
        let mut some = (3..=NAME_LETTERS).rev();
        let letters = some.find(|&n| fits(&self.use_label(t, n))).unwrap_or(0);
        if self.forge.use_short != NAME_LETTERS - letters {
            self.forge.use_short = NAME_LETTERS - letters;
            self.bump_view();
        }
    }

    pub(in crate::model) fn current_spell_link(&self) -> Option<String> {
        if self.screen != Screen::Spellcraft
            || (self.combo().is_none() && !self.share.starts_with("arb"))
        {
            return None;
        }
        let (book, slot) = self.forge_preview();
        encode_shared(
            &self.cat.tables,
            book.slot(slot)?.0,
            book.spell_names.get(usize::from(slot))?,
        )
    }

    pub(in crate::model) fn copy_spell_link(&mut self) -> Vec<UiEffect> {
        self.current_spell_link().map_or_else(Vec::new, |code| {
            self.copy_effect(ids::TOAST_SHARE_COPIED, "Spell link copied", code)
        })
    }

    fn preview_incoming(&mut self, spell: (SpellRef, String), destination: Incoming) -> bool {
        let local = self.book_or_new(destination.book);
        let Some(next) = Trial::shared(
            &self.cat.tables,
            spell,
            destination,
            &local,
            self.forge.spell,
        ) else {
            return false;
        };
        self.forge.trial = Some(next);
        self.forge.testbox_readout = None;
        true
    }

    fn selected_destination(&self, spell: &SpellRef, from_title: bool) -> Incoming {
        Incoming {
            book: self.home_for(spell, self.forge.spell),
            slot: self.forge.spell,
            from_title,
        }
    }

    /// A browser fragment is never a request to leave a game, edit a
    /// document, send presence to a party or resolve a connection prompt.
    pub(in crate::model) fn try_spell_link(&mut self, fragment: &str) {
        if self.screen != Screen::Title
            || !self.modals.is_empty()
            || self.room.is_some()
            || self.pending.is_some()
            || self.party.state.is_some()
            || self.party.conn != crate::PartyConnStatus::Disconnected
        {
            self.toast(ids::TOAST_PROFILE_NOTICE, SESSION_BUSY);
            return;
        }
        let Some(shared) = decode_shared(&self.cat.tables, fragment) else {
            self.toast(ids::TOAST_PROFILE_NOTICE, INVALID_LINK);
            return;
        };
        self.toasts
            .retain(|(_, message, _)| !matches!(message.as_str(), INVALID_LINK | SESSION_BUSY));
        self.open_forge(Screen::Title);
        let destination = self.selected_destination(&shared.0, true);
        self.preview_incoming(shared, destination);
    }

    pub(in crate::model) fn preview_pasted_spell(&mut self, text: &str) -> bool {
        if self.screen != Screen::Spellcraft || self.combo().is_some() {
            return false;
        }
        pasted(text)
            .and_then(|s| decode_shared(&self.cat.tables, s))
            .is_some_and(|s| {
                let destination = self.selected_destination(&s.0, false);
                self.preview_incoming(s, destination)
            })
    }

    pub(super) fn move_destination(&mut self, book_delta: usize, slot_delta: isize) {
        let Some(trial) = self.forge.trial.as_ref() else {
            return;
        };
        let Some(mut dest) = trial.incoming() else {
            return;
        };
        // A new book is one of the choices, unless the list is full.
        let list = self.books_on_desk();
        let choices = list.entries.len() + usize::from(!list.is_full());
        dest.book = (dest.book + book_delta) % choices;
        dest.slot = (dest.slot as isize + slot_delta).rem_euclid(SLOTS as isize) as u8;
        self.preview_incoming((trial.spells[0].clone(), trial.labels[0].clone()), dest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Catalog, PartyConnStatus, UiAction};
    use std::sync::Arc;

    const LINK: &str = "#spell=1.triple_cast.spark_bolt.on_impact.lobbed_bomb";
    fn title() -> UiModel {
        UiModel::new(Arc::new(Catalog::stub()), 311)
    }

    fn saved_books(m: &UiModel) -> Vec<Spellbook> {
        m.codex.entries.iter().map(|e| e.book.clone()).collect()
    }

    fn click(m: &mut UiModel, id: ids::FixedId) -> Vec<UiEffect> {
        m.update(UiAction::Click(id.id()))
    }

    #[test]
    fn both_comparison_rows_use_their_own_damage() {
        let mut m = super::super::super::tests::workshop();
        assert!(
            m.preview_pasted_spell("#spell=1.ball.element-Acid.on_impact.gas.element-Electricity")
        );
        for button in [ids::BTN_COMBO_A, ids::BTN_COMBO_B] {
            click(&mut m, button);
            let view = m.view();
            let chips =
                |id: ids::FixedId| view.nodes[&id.id()].tooltip.as_ref().unwrap().chips.clone();
            let a = chips(ids::BTN_COMBO_A);
            assert!(a.contains(&"together 18 per second".to_owned()), "{a:?}");
            assert!(!chips(ids::BTN_COMBO_B).contains(&"together 18 per second".to_owned()));
        }
    }

    #[test]
    fn spell_fragment_has_one_strict_meaning_and_round_trips_materials() {
        let m = title();
        let t = &m.cat.tables;
        for code in [
            LINK,
            "#spell=1.spark_bolt",
            "#spell=1.alchemical_flask-Oil.on_impact.material_trail-Acid.spark_bolt.bouncy",
            "#spell=1.spark_bolt.triple_cast",
            "#spell=1.spark_bolt.bouncy.bouncy.bouncy.bouncy.bouncy",
        ] {
            let spell = decode(t, code).expect(code);
            assert_eq!(encode(t, &spell).as_deref(), Some(code));
        }
        assert!(decode(t, &format!("{LINK}{}", "x".repeat(MAX_FRAGMENT))).is_none());
        for bad in [
            "",
            "#spell=0.spark_bolt",
            "#spell=1.",
            "1.spark_bolt",
            "#spell=1.spark_bolt.",
            "#spell=1.on_impact.bouncy",
            "#spell=1.spark_bolt-Water",
            "#spell=1.alchemical_flask",
            "#spell=1.alchemical_flask-Air",
            "#spell=1.unknown.spark_bolt",
            "#spell=1.spark_bolt&room=123456",
            "#spell=1.spark_bolt!x",
            "#spell=1.spark_bolt%2Eunknown",
            "#spell=1.spark_bolt\n",
            "#spell=1.☀",
            "#spell=1.spark_bolt~0000000000000001",
        ] {
            assert!(decode(t, bad).is_none(), "{bad:?}");
        }
        for bad in [
            "javascript:example",
            "https://abc/#",
            "https://abc/path",
            "https://user@example.org/",
            "https://example.org?room=test",
        ] {
            assert!(pasted(&format!("{bad}{LINK}")).is_none());
        }
    }

    #[test]
    fn a_shared_override_follows_a_not_b_and_survives_destination_changes() {
        let mut m = title();
        let label = "Rain ✦ 雨";
        let shared = decode(&m.cat.tables, LINK).unwrap();
        let named = encode_shared(&m.cat.tables, &shared, label).unwrap();
        assert!(named.starts_with(NAMED) && !named.contains(label));
        m.load_books(vec![(
            m.cat.fresh_book(),
            content::ItemLooks::default_templates(),
        )]);
        let destination = m.selected_destination(&shared, true);
        m.codex.entries[destination.book].book.spell_names[usize::from(destination.slot)] =
            "Mine".into();
        m.update(UiAction::TrySpell(named.clone()));
        assert_eq!(m.current_spell_link().unwrap(), named);
        click(&mut m, ids::BTN_COMBO_NEXT);
        click(&mut m, ids::BTN_COMBO_PREV);
        click(&mut m, ids::BTN_COMBO_B);
        if let Some(local) = m.current_spell_link() {
            assert_eq!(decode_shared(&m.cat.tables, &local).unwrap().1, "Mine");
        }
        click(&mut m, ids::BTN_COMBO_USE);
        assert_eq!(
            m.active_book().spell_names[usize::from(destination.slot)],
            label
        );
        click(&mut m, ids::BTN_CRAFT_CLEAR_SPELL);
        assert_eq!(
            m.active_book().spell_names[usize::from(destination.slot)],
            "Mine"
        );
        assert!(m.preview_pasted_spell(LINK));
        click(&mut m, ids::BTN_COMBO_USE);
        assert!(m.active_book().spell_names[usize::from(destination.slot)].is_empty());
    }

    #[test]
    fn a_shared_spell_that_a_ready_made_book_has_no_points_for_goes_into_a_new_book() {
        let mut m = super::super::super::tests::workshop();
        click(&mut m, ids::BTN_CRAFT_CANCEL);
        click(&mut m, ids::BTN_DISCARD_CONFIRM);
        let made = saved_books(&m);
        m.update(UiAction::TrySpell("#spell=1.ball.on_impact.line".into()));
        let label = |m: &UiModel| m.view().nodes[&ids::BTN_COMBO_USE.id()].label.clone();
        assert_eq!(label(&m), "Use A in New book · Spell 1");
        // Every book is a choice, and so is the new one.
        for book in &made {
            click(&mut m, ids::BTN_COMBO_MINE);
            assert_eq!(label(&m), format!("Use A in {} · Spell 1", book.name));
        }
        click(&mut m, ids::BTN_COMBO_MINE);
        click(&mut m, ids::BTN_COMBO_USE);
        assert_eq!(m.active_book().spells[0].0.len(), 3);
        assert!(m.view().nodes[&ids::BTN_CRAFT_SAVE_BACK.id()].enabled);
        click(&mut m, ids::BTN_CRAFT_SAVE_BACK);
        let books = saved_books(&m);
        assert_eq!(books[..made.len()], made[..]);
        assert_eq!(books.len(), made.len() + 1);
        assert_eq!(m.lab_book().name, "New book");
        // The player's own book is where the next one goes.
        m.update(UiAction::TrySpell("#spell=1.ball.on_impact.line".into()));
        assert_eq!(label(&m), "Use A in New book · Spell 1");
        click(&mut m, ids::BTN_COMBO_USE);
        assert_eq!(m.books_on_desk().entries.len(), books.len());
    }

    #[test]
    fn named_fragments_validate_bytes_before_opening_a_draft() {
        let m = title();
        let recipe = LINK.strip_prefix(PREFIX).unwrap();
        for token in ["", "z0", "0", "0a", "e280ae", "ff", "20", "ä"] {
            assert!(decode_shared(&m.cat.tables, &format!("{NAMED}{token}.{recipe}")).is_none());
        }
        let max = "🌧".repeat(20);
        let shared = decode(&m.cat.tables, LINK).unwrap();
        let code = encode_shared(&m.cat.tables, &shared, &max).unwrap();
        assert_eq!(
            decode_shared(&m.cat.tables, &code),
            Some((shared.clone(), max.clone()))
        );
        assert!(encode_shared(&m.cat.tables, &shared, &(max + "x")).is_none());
    }

    #[test]
    fn links_never_navigate_away_from_an_existing_session() {
        for busy in 0..6 {
            let mut m = title();
            match busy {
                0 => {
                    click(&mut m, ids::STATION_HUB_CRAFTING);
                    m.forge_rename("Candy".into());
                }
                1 => {
                    m.update(UiAction::Key("Comma".into()));
                }
                2 => {
                    m.party.conn = PartyConnStatus::Connected;
                }
                3 => {
                    m.pending = Some((crate::model::Pending::Join, 0));
                }
                4 => {
                    m.screen = Screen::Match { sandbox: false };
                }
                _ => {
                    m.screen = Screen::Replay;
                }
            }
            let before = (m.screen, m.modals.clone(), m.active_book());
            assert!(m.update(UiAction::TrySpell(LINK.into())).is_empty());
            assert_eq!(before, (m.screen, m.modals.clone(), m.active_book()));
            assert!(m.combo().is_none());
        }
    }

    #[test]
    fn preview_has_no_effects_and_save_changes_only_the_chosen_custom_slot() {
        let mut m = title();
        let old = saved_books(&m);
        assert!(
            m.update(UiAction::TrySpell("#spell=1.no_such_rune".into()))
                .is_empty()
        );
        assert_eq!(m.screen, Screen::Title);
        assert!(m.update(UiAction::TrySpell(LINK.into())).is_empty());
        assert_eq!(m.screen, Screen::Spellcraft);
        assert!(!m.toasts.iter().any(|(_, text, _)| text == INVALID_LINK));
        assert!(m.combo().unwrap().shared);
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 4);
        assert_eq!(
            click(&mut m, ids::BTN_SHARE_SPELL),
            vec![UiEffect::CopyToClipboard(LINK.into())]
        );
        click(&mut m, ids::BTN_COMBO_B);
        assert_ne!(
            click(&mut m, ids::BTN_SHARE_SPELL),
            vec![UiEffect::CopyToClipboard(LINK.into())]
        );
        assert_eq!(saved_books(&m), old);
        assert!(m.update(UiAction::Key("Escape".into())).is_empty());
        assert!(m.leaks().is_empty());
        assert_eq!(m.screen, Screen::Title);

        m.update(UiAction::TrySpell(LINK.into()));
        click(&mut m, ids::BTN_COMBO_MINE);
        click(&mut m, ids::BTN_COMBO_PREV);
        assert_eq!(
            m.view().nodes[&ids::READOUT_COMBO_RULE.id()].label,
            "Volta · Spell 7"
        );
        let shared = decode(&m.cat.tables, LINK).unwrap();
        click(&mut m, ids::BTN_COMBO_B);
        assert_eq!(m.active_book().spells[0], *old[1].slot(6).unwrap().0);
        assert!(
            click(&mut m, ids::BTN_COMBO_USE)
                .iter()
                .all(|e| matches!(e, UiEffect::Testbox(_)))
        );
        let mut expected = old.clone();
        *expected[1].slot_mut(6).unwrap().0 = shared;
        assert_eq!(m.active_book(), expected[1]);
        assert_eq!(saved_books(&m), old);
        assert_eq!(m.forge_preview().1, 6);
        assert!(m.update(UiAction::Key("Escape".into())).is_empty());
        assert_eq!(m.modals(), &[Modal::ConfirmDiscard]);
        click(&mut m, ids::BTN_DISCARD_CANCEL);
        assert!(
            click(&mut m, ids::BTN_CRAFT_SAVE_BACK)
                .iter()
                .any(|e| matches!(e, UiEffect::Storage(_)))
        );
        assert_eq!(saved_books(&m), expected);
    }

    #[test]
    fn back_restores_receiver_selection_and_all_original_books() {
        let mut m = title();
        let saved = saved_books(&m);
        let entry = (m.forge.sel, m.forge.spell);
        m.update(UiAction::TrySpell(LINK.into()));
        for id in [ids::BTN_COMBO_MINE, ids::BTN_COMBO_NEXT, ids::BTN_COMBO_USE] {
            click(&mut m, id);
        }
        assert_ne!(m.forge.spell, entry.1);
        assert!(click(&mut m, ids::BTN_CRAFT_CANCEL).is_empty());
        assert_eq!(m.modals(), &[Modal::ConfirmDiscard]);
        assert!(click(&mut m, ids::BTN_DISCARD_CONFIRM).is_empty());
        assert_eq!((m.forge.sel, m.forge.spell), entry);
        assert_eq!(saved_books(&m), saved);
        assert_eq!(m.screen, Screen::Title);
    }

    #[test]
    fn pasting_into_an_unsaved_draft_offers_cancel_and_one_step_undo() {
        let mut m = title();
        click(&mut m, ids::STATION_HUB_CRAFTING);
        m.forge_rename("Private name".into());
        let draft = m.active_book();
        let saved = saved_books(&m);
        for action in [ids::BTN_COMBO_BACK, ids::BTN_COMBO_USE] {
            click(&mut m, ids::BTN_CRAFT_IMPORT);
            m.update(UiAction::Type {
                id: ids::INPUT_IMPORT_CODE.id(),
                text: format!("https://example.org/{LINK}"),
            });
            assert!(click(&mut m, ids::BTN_IMPORT_CONFIRM).is_empty());
            assert!(m.combo().unwrap().shared);
            click(&mut m, action);
            assert_eq!(m.screen, Screen::Spellcraft);
            if action == ids::BTN_COMBO_USE {
                click(&mut m, ids::BTN_CRAFT_EXPORT);
                assert_eq!(
                    click(&mut m, ids::BTN_SHARE_SPELL),
                    vec![UiEffect::CopyToClipboard(LINK.into())]
                );
                click(&mut m, ids::BTN_SHARE_CLOSE);
                click(&mut m, ids::BTN_CRAFT_CLEAR_SPELL);
            }
            assert_eq!(m.active_book(), draft);
            assert_eq!(saved_books(&m), saved);
        }
    }
}

#[cfg(test)]
mod workshop_migration {
    use super::*;

    #[test]
    fn imported_legacy_links_share_only_modern_runes_and_keep_the_wall() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        let modern =
            "#spell=1.ball.explosive.on_impact.ball.create_terrain-Crystal~1818181818181818";
        let imported = decode(&t, "#spell=1.lobbed_bomb.on_impact.earth_pillar-Crystal").unwrap();
        assert_eq!(encode(&t, &imported).as_deref(), Some(modern));
        assert_eq!(decode(&t, modern).unwrap(), imported);
        let gas = decode(&t, "#spell=1.gas.aether").unwrap();
        assert_eq!(
            encode(&t, &gas).as_deref(),
            Some("#spell=1.gas.element-ArcaneFlux")
        );
        assert!(decode(&t, "#spell=1.world_brush-Metal").is_none());
    }
}

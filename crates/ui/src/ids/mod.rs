//! The QA id registry (tech §10.1, UA Part III).
//!
//! Every `UiQaId` in UA Part III is declared exactly once, in [`registry`]: fixed ids as
//! [`FixedId`] constants, indexed and named families (`btn.hud.spell.<0..7>`,
//! `tab.wardrobe.slot.<hat|robe|focus|tombstone>`) as [`FamilyId`] constants. The only ways to
//! build a [`QaId`] go through them (or [`QaId::parse`], which checks against them), so an
//! undeclared id cannot be constructed. The registry is also the denominator for coverage (UI-2).

mod registry;

pub use registry::*;

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A validated, dot-delimited UI QA id such as `btn.title.quick_duel` or `btn.hud.spell.2`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QaId(Arc<str>);

impl QaId {
    /// Parses and validates against the registry.
    pub fn parse(s: &str) -> Option<QaId> {
        if FIXED.iter().any(|f| f.0 == s) || FAMILIES.iter().any(|f| f.matches(s)) {
            Some(QaId(Arc::from(s)))
        } else {
            None
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Layout scope of this id (`Both`, `Desktop`, or `CompactTouch`; mobile spec §7.1).
    pub fn scope(&self) -> crate::Scope {
        registry::scope(&self.0)
    }
}

impl core::fmt::Display for QaId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for QaId {
    type Error = UnknownQaId;
    fn try_from(s: String) -> Result<QaId, UnknownQaId> {
        QaId::parse(&s).ok_or(UnknownQaId(s))
    }
}

impl From<QaId> for String {
    fn from(id: QaId) -> String {
        id.0.to_string()
    }
}

/// A string that is not a registered QA id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownQaId(pub String);

impl core::fmt::Display for UnknownQaId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "unregistered UI QA id `{}`", self.0)
    }
}

/// A single declared id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedId(pub &'static str);

impl FixedId {
    pub fn id(self) -> QaId {
        QaId(Arc::from(self.0))
    }

    pub fn scope(self) -> crate::Scope {
        registry::scope(self.0)
    }
}

impl From<FixedId> for QaId {
    fn from(f: FixedId) -> QaId {
        f.id()
    }
}

/// A declared family of ids: `prefix.<slot>` or `prefix.<slot>.suffix`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyId {
    pub prefix: &'static str,
    /// Empty when the slot is last.
    pub suffix: &'static str,
    pub family: Family,
}

/// What may fill a family's slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Integers in `lo..hi`.
    Indexed(u16, u16),
    /// Exactly these names.
    Named(&'static [&'static str]),
    /// Any `[a-z0-9_]+` (ids that come from content data, e.g. module ids).
    Open,
}

impl FamilyId {
    /// The id for index `i`, if this is an indexed family and `i` is in range.
    pub fn at(self, i: u16) -> Option<QaId> {
        match self.family {
            Family::Indexed(lo, hi) if (lo..hi).contains(&i) => Some(self.build(&i.to_string())),
            _ => None,
        }
    }

    /// The id for `name`, if this is a named family listing it or an open family.
    pub fn named(self, name: &str) -> Option<QaId> {
        self.slot_ok_named(name).then(|| self.build(name))
    }

    /// Every concrete id of a closed family (empty for `Open`). For coverage reports.
    pub fn all(self) -> Vec<QaId> {
        match self.family {
            Family::Indexed(lo, hi) => (lo..hi).map(|i| self.build(&i.to_string())).collect(),
            Family::Named(names) => names.iter().map(|n| self.build(n)).collect(),
            Family::Open => Vec::new(),
        }
    }

    /// The family's pattern, e.g. `hud.artificer.<0..6>.hp`.
    pub fn pattern(self) -> String {
        let slot = match self.family {
            Family::Indexed(lo, hi) => format!("<{lo}..{hi}>"),
            Family::Named(names) => format!("<{}>", names.join("|")),
            Family::Open => "<id>".to_owned(),
        };
        self.build(&slot).0.to_string()
    }

    fn build(self, slot: &str) -> QaId {
        if self.suffix.is_empty() {
            QaId(Arc::from(format!("{}.{slot}", self.prefix)))
        } else {
            QaId(Arc::from(format!("{}.{slot}.{}", self.prefix, self.suffix)))
        }
    }

    fn slot_ok_named(self, s: &str) -> bool {
        match self.family {
            Family::Named(names) => names.contains(&s),
            Family::Open => {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            }
            Family::Indexed(..) => false,
        }
    }

    fn matches(self, s: &str) -> bool {
        let Some(rest) = s
            .strip_prefix(self.prefix)
            .and_then(|r| r.strip_prefix('.'))
        else {
            return false;
        };
        let slot = if self.suffix.is_empty() {
            rest
        } else {
            match rest
                .strip_suffix(self.suffix)
                .and_then(|r| r.strip_suffix('.'))
            {
                Some(slot) => slot,
                None => return false,
            }
        };
        match self.family {
            Family::Indexed(lo, hi) => {
                // Canonical decimal only: no sign, no leading zeros.
                slot.parse::<u16>()
                    .is_ok_and(|i| (lo..hi).contains(&i) && i.to_string() == slot)
            }
            _ => self.slot_ok_named(slot),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_no_duplicates_or_overlaps() {
        let mut seen = std::collections::BTreeSet::new();
        for f in FIXED {
            assert!(seen.insert(f.0.to_owned()), "duplicate fixed id {}", f.0);
            assert!(
                f.0.split('.').count() >= 2
                    && f.0.bytes().all(|b| b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'_'
                        || b == b'.'),
                "malformed id {}",
                f.0
            );
            // A fixed id must not also be claimed by a family.
            assert!(
                !FAMILIES.iter().any(|fam| fam.matches(f.0)),
                "{} is also a family member",
                f.0
            );
        }
        for fam in FAMILIES {
            for id in fam.all() {
                assert!(seen.insert(id.as_str().to_owned()), "duplicate id {id}");
            }
        }
    }

    #[test]
    fn no_legacy_wand_wizard_forge_ids_in_registry() {
        for f in FIXED {
            for banned in ["wand", "wizard", "forge"] {
                assert!(
                    !f.0.contains(banned),
                    "legacy token `{banned}` in fixed id `{}`",
                    f.0
                );
            }
        }
        for fam in FAMILIES {
            let pat = fam.pattern();
            for banned in ["wand", "wizard", "forge"] {
                assert!(
                    !pat.contains(banned),
                    "legacy token `{banned}` in family `{pat}`"
                );
            }
        }
    }

    #[test]
    fn families_build_and_parse() {
        assert_eq!(BTN_HUD_SPELL.at(6).unwrap().as_str(), "btn.hud.spell.6");
        assert_eq!(BTN_HUD_SPELL.at(7), None);
        assert_eq!(
            HUD_ARTIFICER_HP.at(1).unwrap().as_str(),
            "hud.artificer.1.hp"
        );
        assert_eq!(
            TAB_WARDROBE_SLOT.named("focus").unwrap().as_str(),
            "tab.wardrobe.slot.focus"
        );
        assert_eq!(TAB_WARDROBE_SLOT.named("wand"), None);
        assert_eq!(
            CARD_CRAFT_RUNE.named("lobbed_bomb").unwrap().as_str(),
            "card.craft.rune.lobbed_bomb"
        );
        assert_eq!(
            PALETTE_CANVAS_MAT.at(0),
            None,
            "Air is not a palette swatch"
        );
        assert_eq!(HUD_ARTIFICER_STAIN.pattern(), "hud.artificer.<0..6>.stain");

        for ok in [
            "btn.title.quick_duel",
            "btn.hud.spell.0",
            "btn.hud.spell.6",
            "hud.artificer.5.danger",
            "err.canvas.safe_footing",
            "btn.craft.util.gust_wave",
            "filter.craft.category.enhancement",
            "btn.craft.clear_spell",
            "err.import.old_spellbook",
            "btn.controls.bind.match.swift.0",
            "btn.controls.bind.match.slot.6.1",
            "btn.controls.reset_defaults",
            "err.controls.conflict",
        ] {
            assert!(QaId::parse(ok).is_some(), "{ok}");
        }
        for bad in [
            "btn.title.nope",
            "btn.hud.spell.7",
            "btn.hud.spell.01",
            "btn.hud.wand.0",
            "hud.wizard.1.hp",
            "hud.artificer.1",
            "hud.artificer.x.hp",
            "card.craft.rune.",
            "card.craft.rune.Bad",
            "btn.controls.bind.ui.pause.0",
            "btn.controls.bind.match.swift.2",
        ] {
            assert!(QaId::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn serde_rejects_unregistered_ids() {
        let ok: QaId = serde_json::from_str("\"screen.title\"").unwrap();
        assert_eq!(ok, SCREEN_TITLE.id());
        assert!(serde_json::from_str::<QaId>("\"screen.nowhere\"").is_err());
    }

    #[test]
    fn scopes_match_mobile_spec() {
        use crate::{LayoutMode, Scope};
        for id in [
            HOLD_HUD_TOUCH_LEFT,
            HOLD_HUD_TOUCH_RIGHT,
            HOLD_HUD_TOUCH_HOVER,
            BTN_HUD_TOUCH_PASS,
            BTN_HUD_TOUCH_CANCEL_CAST,
            PANEL_MOBILE_EDITOR_GATE,
            BTN_CANVAS_EDIT,
            TAB_CANVAS_TOOLS,
            TAB_CANVAS_MATTER,
            TAB_CANVAS_STAMPS,
            TAB_CANVAS_WORLD,
            BTN_WARDROBE_EDIT,
            TAB_WARDROBE_OUTFITS,
            TAB_ANVIL_PALETTE,
            TAB_ANVIL_INKS,
            TAB_ANVIL_SHAPES,
            BTN_SETTINGS_TOUCH_CONTROLS,
        ] {
            assert_eq!(id.scope(), Scope::CompactTouch, "{}", id.0);
            assert!(id.scope().includes(LayoutMode::CompactTouch));
            assert!(!id.scope().includes(LayoutMode::Desktop));
        }
        for id in [
            "btn.controls.bind.match.swift.0",
            "btn.controls.bind.match.swift.1",
            "btn.controls.reset_defaults",
            "err.controls.conflict",
        ] {
            let qa = QaId::parse(id).expect(id);
            assert_eq!(qa.scope(), Scope::Desktop, "{id}");
            assert!(qa.scope().includes(LayoutMode::Desktop));
            assert!(!qa.scope().includes(LayoutMode::CompactTouch));
        }
        for id in [
            "screen.title",
            "screen.world_canvas",
            "screen.pixel_wardrobe",
            "btn.title.world_canvas",
            "btn.title.wardrobe",
            "btn.lobby.open_wardrobe",
            "tool.canvas.pencil",
            "btn.craft.paint_item",
            "modal.anvil",
            "palette.anvil.custom.6",
            "canvas.anvil.grid",
            "slider.canvas.brush_size",
            "btn.canvas.save",
            "canvas.canvas.level",
            "err.canvas.import_failed",
            "palette.canvas.mat.2",
            "stamp.canvas.prefab.gunpowder_keg",
            "err.canvas.spawns",
            "btn.canvas.exit",
            "canvas.wardrobe.grid",
            "input.wardrobe.epitaph",
            "btn.wardrobe.export",
            "err.wardrobe.too_transparent",
            "tab.wardrobe.slot.hat",
            "tab.wardrobe.slot.focus",
            "list.wardrobe.preset.lamplighter",
            "palette.wardrobe.color.0",
            "btn.wardrobe.cancel",
            "btn.wardrobe.save_back",
            "screen.spellcraft",
            "tab.craft.preset.0",
            "canvas.craft.testbox",
            "btn.hud.spell.0",
            "btn.hud.spell.6",
            "btn.hud.utility",
        ] {
            let qa = QaId::parse(id).expect(id);
            assert_eq!(qa.scope(), Scope::Both, "{id}");
            assert!(qa.scope().includes(LayoutMode::Desktop));
            assert!(qa.scope().includes(LayoutMode::CompactTouch));
        }
    }

    /// Normalize pre-SB-4 UA Part III ids via the Pass B rename table (`artificer-spec.md` §8)
    /// so this test passes both before and after SB-4 updates `docs/ui-and-audio-spec.md`.
    fn normalize_pass_b(tok: &str) -> String {
        let mut s = tok
            .replace("screen.spellforge", "screen.spellcraft")
            .replace("btn.title.spellforge", "btn.title.spellcraft")
            .replace("btn.lobby.open_forge", "btn.lobby.open_craft")
            .replace("btn.sandbox.forge", "btn.sandbox.craft")
            .replace("hud.dock.wands", "hud.dock.spells")
            .replace("hud.selected_wand", "hud.selected_spell")
            .replace("btn.hud.wand", "btn.hud.spell")
            .replace("hud.wizard", "hud.artificer")
            .replace("slot.forge.module", "slot.craft.rune")
            .replace("card.forge.module", "card.craft.rune")
            .replace("tab.forge.wand", "tab.craft.spell")
            .replace("meter.forge.wand_budget", "meter.craft.spell_budget")
            .replace("readout.forge.wand_stats", "readout.craft.spell_stats")
            .replace(".forge.", ".craft.");
        if s.starts_with("tab.wardrobe.slot.<") {
            s = s.replace("|wand|", "|focus|");
        }
        s
    }

    /// Every id the UA spec names must be registered (UI-2's denominator). Scans backticked
    /// tokens in UA Part III whose first segment is a node role.
    #[test]
    fn registry_covers_the_ui_spec() {
        const SPEC: &str = include_str!("../../../../docs/ui-and-audio-spec.md");
        /// Prose examples in UA §3.1, not real ids.
        const ALLOW: &[&str] = &["hud.badge.stain", "slot.forge.wand.0", "slot.craft.spell.0"];
        /// Ids the UA spec already names for specified units that have not landed yet (Docs-Align
        /// wrote them into Part III). The unit that builds a screen registers its ids and deletes
        /// its entries here, so this list only ever shrinks.
        const PLANNED: &[&str] = &[
            // Prof-2 (profiles, cloud sync)
            "btn.profile.open_data_folder",
            "list.profile.feats",
            "modal.profile_delete_cloud",
            "modal.profile_import",
            "modal.profile_sign_out",
            "modal.profile_sync_conflict",
            "modal.profile_sync_link",
            "panel.profile.sync_card",
            "select.profile.title",
            // Lives-1
            "hud.artificer.<idx>.lives",
            "select.lobby.lives",
            "btn.hud.respawn.confirm",
            // Live and WeGo
            "select.lobby.play_style",
            "btn.hud.plan.lock",
            "btn.hud.plan.reset",
            // Native client (Nat-3/Nat-4)
            "badge.lobby.native_online_note",
            "btn.mismatch.open_releases",
            "btn.pause.quit_desktop",
            "btn.title.quit",
            "err.join.p2p_browser_only",
            "modal.version_mismatch",
            "select.settings.window_mode",
            "toggle.settings.mute_unfocused",
            "toggle.settings.vsync",
            // Replays and Inspect
            "btn.inspect.save_book",
            "btn.inspect.save_skin",
            "panel.hud.inspect",
            // Lobby guidance
            "badge.lobby.guidance",
        ];
        const ROLES: &[&str] = &[
            "screen", "modal", "btn", "badge", "input", "select", "err", "toast", "list", "tab",
            "slot", "filter", "card", "meter", "readout", "canvas", "tool", "slider", "toggle",
            "palette", "stamp", "hud", "panel", "hold",
        ];
        let part3 = &SPEC[SPEC.find("## Part III").expect("UA Part III")..];
        let mut missing = Vec::new();
        let mut checked = 0;
        for (i, tok) in part3.split('`').enumerate() {
            let is_id = i % 2 == 1
                && tok.contains('.')
                && ROLES.contains(&tok.split('.').next().unwrap_or(""))
                && tok.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.<>|\\".contains(&b)
                });
            if !is_id || ALLOW.contains(&tok) {
                continue;
            }
            checked += 1;
            let norm = normalize_pass_b(tok);
            let tok = norm.as_str();
            if PLANNED.contains(&tok) {
                continue;
            }
            let ok = if let Some(at) = tok.find(".<") {
                // Family pattern: `prefix.<slot>`, `prefix.<slot>.suffix`, or `prefix.<slot>.<a|b>`.
                let prefix = &tok[..at];
                let suffix = tok[at..].split_once(">.").map_or("", |(_, s)| s);
                if let Some(variants) = suffix.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
                    variants
                        .split('|')
                        .all(|v| FAMILIES.iter().any(|f| f.prefix == prefix && f.suffix == v))
                } else {
                    FAMILIES
                        .iter()
                        .any(|f| f.prefix == prefix && f.suffix == suffix)
                }
            } else if let Some((left, _)) = tok.split_once("..") {
                // Range shorthand: `btn.hud.spell.0..6`.
                let prefix = left.rsplit_once('.').map_or("", |(p, _)| p);
                FAMILIES.iter().any(|f| f.prefix == prefix)
            } else {
                QaId::parse(tok).is_some()
            };
            if !ok {
                missing.push(tok.to_owned());
            }
        }
        missing.sort();
        missing.dedup();
        assert!(
            checked > 150,
            "scanned only {checked} ids; did the doc format change?"
        );
        assert!(
            missing.is_empty(),
            "ids in the UA spec but not in ui::ids: {missing:?}"
        );
    }
}

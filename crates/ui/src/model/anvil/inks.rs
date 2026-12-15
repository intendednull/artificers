//! Each book stores one seven-ink palette. Editing an icon must leave the
//! pixels *and the colours they point at* intact on every other icon.
use super::{BookSel, ItemKind, ItemLook, ItemLooks, UiModel};
use content::pixel::{
    CURATED_PALETTE, CUSTOM_SLOT_START, CUSTOM_SLOTS, CustomPalette, MAX_PIXEL_INDEX,
};

/// One bit per custom ink, including pure black. Shared with the local profile
/// adapter for art from newer builds that is hidden from this editor.
pub fn used_inks(pixels: &[u8]) -> u8 {
    pixels
        .iter()
        .filter(|&&p| (CUSTOM_SLOT_START..=MAX_PIXEL_INDEX).contains(&p))
        .fold(0, |mask, &p| mask | 1 << (p - CUSTOM_SLOT_START))
}

pub(super) fn item_inks(item: &ItemLook) -> u8 {
    item.pixels.as_deref().map_or(0, used_inks)
}

pub(in crate::model) fn used_palette(mut palette: CustomPalette, used: u8) -> CustomPalette {
    for (i, rgb) in palette.iter_mut().enumerate() {
        if used & (1 << i) == 0 {
            *rgb = [0; 3];
        }
    }
    palette
}

pub(super) struct Plan {
    pub(super) palette: CustomPalette,
    indices: [u8; CUSTOM_SLOTS],
}

impl Plan {
    /// Keep the original indices whenever possible. On a collision, share
    /// exact matches first, then allocate distinct inks into free slots.
    /// No approximation. Failing to fit leaves the draft editable.
    fn fit(base: CustomPalette, mut locked: u8, incoming: CustomPalette, used: u8) -> Option<Self> {
        let mut result = Self {
            palette: incoming,
            indices: std::array::from_fn(|i| CUSTOM_SLOT_START + i as u8),
        };
        let mut conflicts = false;
        for (i, rgb) in base.iter().enumerate() {
            if locked & (1 << i) != 0 {
                result.palette[i] = *rgb;
                conflicts |= used & (1 << i) != 0 && *rgb != incoming[i];
            }
        }
        if !conflicts {
            return Some(result);
        }
        for (i, rgb) in incoming.iter().enumerate() {
            if used & (1 << i) == 0 {
                continue;
            }
            // A built-in match does not consume a slot. Resolve it before
            // allocating so a later unique colour always gets its chance.
            if let Some(n) = CURATED_PALETTE.iter().position(|c| c == rgb) {
                result.indices[i] = 1 + n as u8;
                continue;
            }
            let slots = 0..CUSTOM_SLOTS;
            let target = slots
                .clone()
                .find(|&j| locked & (1 << j) != 0 && result.palette[j] == *rgb)
                .or_else(|| (locked & (1 << i) == 0).then_some(i))
                .or_else(|| slots.clone().find(|&j| locked & (1 << j) == 0))?;
            result.palette[target] = *rgb;
            result.indices[i] = CUSTOM_SLOT_START + target as u8;
            locked |= 1 << target;
        }
        Some(result)
    }

    pub(super) fn apply(&self, look: &mut ItemLook) {
        if let Some(pixels) = &mut look.pixels {
            for p in pixels {
                if (CUSTOM_SLOT_START..=MAX_PIXEL_INDEX).contains(p) {
                    *p = self.indices[usize::from(*p - CUSTOM_SLOT_START)];
                }
            }
        }
    }
}

impl UiModel {
    fn hidden_inks(&self, book: usize, slot: usize) -> u8 {
        if self.newer_art[book] & (1 << slot) != 0 {
            self.newer_inks[book * sim::SLOTS + slot]
        } else {
            0
        }
    }

    /// A staged imported book or a copied preset can retain a hidden item
    /// where it supplies a slot default. Its colours must survive too.
    pub(in crate::model) fn stage_item_art(&mut self, book: usize, mut looks: ItemLooks) {
        let mut locked = 0;
        let mut used = 0;
        for (i, item) in looks.items.iter().enumerate() {
            if *item == ItemLook::template(ItemKind::SLOT_DEFAULTS[i]) {
                locked |= self.hidden_inks(book, i);
            }
            used |= item_inks(item);
        }
        let plan = Plan::fit(self.item_looks[book].custom, locked, looks.custom, used);
        self.forge.staged_looks[book] = plan.map(|plan| {
            for item in &mut looks.items {
                plan.apply(item);
            }
            looks.custom = plan.palette;
            looks
        });
        if self.forge.staged_looks[book].is_none() {
            self.toast(
                crate::ids::TOAST_PROFILE_NOTICE,
                "Spells only. Newer icons need some of the seven inks.",
            );
        }
    }

    /// Pinned colours come from the original book for hidden art and from
    /// the current draft for other visible icons.
    pub(super) fn anvil_plan(&self) -> Option<Plan> {
        let a = &self.anvil;
        let book = self.looks_for_book(a.book_sel);
        let mut palette = book.custom;
        let mut pinned = 0;
        let mut hidden = 0;
        for (i, item) in book.items.iter().enumerate() {
            let is_default = if i == usize::from(a.slot) {
                a.kind == ItemKind::SLOT_DEFAULTS[i] && a.pixels == *a.kind.template_pixels()
            } else {
                pinned |= item_inks(item);
                *item == ItemLook::template(ItemKind::SLOT_DEFAULTS[i])
            };
            if is_default && let BookSel::Custom(b) = a.book_sel {
                hidden |= self.hidden_inks(usize::from(b).min(2), i);
            }
        }
        if let BookSel::Custom(b) = a.book_sel {
            let original = &self.item_looks[usize::from(b).min(2)].custom;
            for (i, rgb) in palette.iter_mut().enumerate() {
                if hidden & (1 << i) != 0 {
                    // A staged repaint may have reused an ink from a hidden
                    // slot. Reverting it must never change a sibling's colour.
                    if pinned & (1 << i) != 0 && *rgb != original[i] {
                        return None;
                    }
                    *rgb = original[i];
                }
            }
        }
        Plan::fit(palette, pinned | hidden, a.custom, used_inks(&a.pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::pixel::resolve_pixel;

    #[test]
    fn every_pair_of_usage_masks_preserves_exact_colours_or_refuses_overflow() {
        let before = std::array::from_fn(|i| [0, i as u8, 20]);
        let next = std::array::from_fn(|i| [1, i as u8, 30]);
        for protected in 0u8..128 {
            for used in 0u8..128 {
                let result = Plan::fit(before, protected, next, used);
                if protected.count_ones() + used.count_ones() > CUSTOM_SLOTS as u32 {
                    assert!(result.is_none());
                    continue;
                }
                let result = result.expect("seven distinct RGB values always fit");
                for i in 0..CUSTOM_SLOTS {
                    if protected & (1 << i) != 0 {
                        assert_eq!(result.palette[i], before[i]);
                    }
                    if used & (1 << i) != 0 {
                        assert_eq!(
                            resolve_pixel(result.indices[i], &result.palette),
                            Some(next[i])
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn shared_colours_and_exact_curated_matches_fit_even_when_full() {
        let base = std::array::from_fn(|i| [i as u8, 2, 5]);
        let mut incoming = [base[5]; CUSTOM_SLOTS];
        incoming[1] = CURATED_PALETTE[20];
        let assigned = Plan::fit(base, 127, incoming, 127).unwrap();
        assert_eq!(assigned.palette, base);
        assert_eq!(assigned.indices, [30, 21, 30, 30, 30, 30, 30]);
        assert_eq!(used_inks(&[0, 24, 25, 31, 32, 255]), 65);
    }
}

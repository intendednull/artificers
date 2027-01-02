//! Two small signs for a newcomer: a dummy over the arch to Practice, paired runes over the anvil.
//! A sign that was used keeps only its picture, on this device for good.
use super::core;
use crate::first_visit::{self, device_knows, device_learns};
use bevy::prelude::*;
use ui::model::{LabSign, Screen};

/// For Practice and for the examples, in the order of `UiModel::set_lab_signs`.
const KEYS: [&str; 2] = ["artificers.sign_practice.v1", "artificers.sign_combos.v1"];
/// Every sign picture has this size, so that both signs are of one height.
pub(crate) const ICON: (usize, usize) = (14, 11);

/// What a sign looks like when the page opens.
fn at_start(used: bool, newcomer: bool) -> LabSign {
    match (used, newcomer) {
        (true, _) => LabSign::Icon,
        (false, true) => LabSign::Words,
        (false, false) => LabSign::Gone,
    }
}

/// `seen`: the player is now in Practice, or looks at the examples, by whichever way.
fn after(signs: [LabSign; 2], seen: [bool; 2], newcomer: bool) -> [LabSign; 2] {
    std::array::from_fn(|i| match signs[i] {
        LabSign::Words if seen[i] => LabSign::Icon,
        LabSign::Words if !newcomer => LabSign::Gone,
        as_before => as_before,
    })
}

pub(super) fn keep(
    mut signs: Local<Option<[LabSign; 2]>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let before = *signs.get_or_insert_with(|| {
        KEYS.map(|key| at_start(device_knows(key), first_visit::newcomer()))
    });
    core::with(|c| {
        // The scripted walks of the plain interface have no first visit.
        if c.mode != crate::play::Mode::Real {
            return;
        }
        let model = &mut c.shell.model;
        let seen = [
            matches!(model.screen(), Screen::Match { sandbox: true }),
            model.screen() == Screen::Spellcraft && model.combo().is_some(),
        ];
        let now = after(before, seen, first_visit::newcomer());
        for i in 0..2 {
            if now[i] != before[i] && now[i] == LabSign::Icon {
                device_learns(KEYS[i]);
            }
        }
        *signs = Some(now);
        model.set_lab_signs(now);
        model.set_newcomer(first_visit::newcomer());
    });
}

#[rustfmt::skip]
const DUMMY: [&str; ICON.1] = [
    ".....####.....",
    ".....#..#.....",
    ".....####.....",
    "..##########..",
    ".....#oo#.....",
    "....#oooo#....",
    "....#oooo#....",
    ".....#oo#.....",
    "......##......",
    "......##......",
    "....######....",
];
#[rustfmt::skip]
const RUNES: [&str; ICON.1] = [
    "....o.........",
    "...o.o........",
    "..o...o..#....",
    ".o.....o#.#...",
    "o.......o..#..",
    ".o.....#.o..#.",
    "..o...#.o....#",
    "...o.o.#....#.",
    "....o...#..#..",
    ".........##...",
    "..............",
];

/// Brass and cyan, like the sketches of the workshop.
pub(crate) fn icons(images: &mut Assets<Image>, brass: Color, cyan: Color) -> [Handle<Image>; 2] {
    [DUMMY, RUNES].map(|rows| {
        let bytes = rows
            .iter()
            .flat_map(|row| row.bytes())
            .flat_map(|cell| match cell {
                b'#' => brass.to_srgba().to_u8_array(),
                b'o' => cyan.to_srgba().to_u8_array(),
                _ => [0; 4],
            })
            .collect();
        super::texture(ICON.0 as u32, ICON.1 as u32, bytes, images)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use LabSign::*;

    #[test]
    fn a_sign_shrinks_after_its_first_use_and_goes_unused_after_five_matches() {
        assert_eq!(at_start(false, true), Words);
        assert_eq!(at_start(false, false), Gone);
        for newcomer in [true, false] {
            assert_eq!(at_start(true, newcomer), Icon);
        }
        assert_eq!(after([Words; 2], [false; 2], true), [Words; 2]);
        assert_eq!(after([Words; 2], [true, false], true), [Icon, Words]);
        assert_eq!(after([Icon, Words], [false, true], true), [Icon; 2]);
        assert_eq!(after([Icon; 2], [false; 2], true), [Icon; 2], "for good");
        assert_eq!(after([Words; 2], [false; 2], false), [Gone; 2]);
        assert_eq!(after([Icon, Words], [false; 2], false), [Icon, Gone]);
        assert_eq!(after([Gone; 2], [true; 2], true), [Gone; 2]);
    }

    #[test]
    fn both_pictures_fill_their_size() {
        for rows in [DUMMY, RUNES] {
            assert!(rows.iter().all(|r| r.len() == ICON.0));
        }
    }
}

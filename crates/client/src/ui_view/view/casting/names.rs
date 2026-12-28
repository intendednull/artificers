//! Two lines on a phone shortcut. The selected title is always shown in full above the dock.
use sim::SLOTS;

// Advances in Pixelify Sans at 11 px, before kerning. Reserving a full em for
// unfamiliar characters keeps a wide custom name inside the brass rim.
fn advance(c: char) -> f32 {
    match c {
        ' ' => 2.2,
        'i' | 'l' | '.' | '!' | '·' | ':' | '|' => 2.442,
        'I' | '1' => 4.444,
        'M' | 'W' | 'm' | 'w' => 8.437,
        'a' | 't' | '#' | '&' => 7.447,
        'j' => 5.445,
        'v' => 6.336,
        '\'' | '*' | ',' | ';' | '^' | '’' | '`' => 2.937,
        '+' | '<' | '>' | '=' | '~' => 6.6,
        '(' | ')' | '[' | ']' => 4.114,
        '"' | '{' | '}' => 5.115,
        '/' | '\\' => 5.819,
        '-' => 3.663,
        '_' => 4.862,
        '%' => 9.537,
        '…' => 7.073,
        '›' => 6.116,
        c if c.is_ascii_graphic() => 6.446,
        _ => 11.,
    }
}

pub(in super::super) fn name_width(text: &str) -> f32 {
    text.chars().map(advance).sum()
}

fn telling(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    const SKIP: &str = "a an the and but or nor as at by for from in into of on onto to up off out with
        about above across after against along among around before behind below beneath beside between
        beyond down during inside near outside over past through toward towards under until upon via
        within without amid amongst despite except like per since than throughout underneath
        versus alongside besides concerning considering following opposite regarding
        round till unlike";
    !word.is_empty()
        && !SKIP
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case(word))
}

/// A generated modifier describes an upgrade, not the spell. It only
/// belongs on the tile when it distinguishes two copies of the same cast.
pub(super) fn shortcuts(
    titles: [&str; SLOTS],
    custom: [bool; SLOTS],
    room: f32,
) -> [String; SLOTS] {
    let base = |i: usize| {
        if custom[i] {
            titles[i]
        } else {
            titles[i].split(" · ").next().unwrap_or_default()
        }
    };
    let labels: [&str; SLOTS] = std::array::from_fn(|i| {
        if (0..SLOTS).any(|j| i != j && base(j) == base(i)) {
            titles[i]
        } else {
            base(i)
        }
    });
    let mut tiles: [String; SLOTS] = std::array::from_fn(|i| {
        let title = labels[i];
        let others = labels
            .iter()
            .enumerate()
            .filter_map(|(j, s)| (j != i).then_some(*s));
        if !custom[i]
            && let Some((cast, upgrade)) = title.split_once(" · ")
        {
            return format!("{}\n{}", clip(cast, room), clip(upgrade, room));
        }
        shorten(title, room, others).unwrap_or_else(|| format!("#{}", i + 1))
    });
    // If shortening erased the only difference, number just the shortened
    // copies. An unabridged name always wins its place.
    let clashes: [bool; SLOTS] = std::array::from_fn(|i| {
        tiles[i].replace('\n', " ") != titles[i]
            && (0..SLOTS).any(|j| i != j && titles[i] != titles[j] && tiles[i] == tiles[j])
    });
    for (i, clash) in clashes.into_iter().enumerate() {
        if clash {
            let first = tiles[i].lines().next().unwrap_or_default();
            tiles[i] = format!("{first}\n#{}", i + 1);
        }
    }
    tiles
}

/// `word` at 11 px, cut to `room` with an ellipsis.
pub(in super::super) fn clip(word: &str, room: f32) -> String {
    if name_width(word) <= room {
        return word.to_owned();
    }
    let mut used = advance('…');
    let mut prefix: String = word
        .chars()
        .take_while(|c| {
            used += advance(*c);
            used <= room
        })
        .collect();
    prefix.push('…');
    prefix
}

/// Try a word boundary, then the join in a compound. A long single
/// word can use both rows, retaining its ending even at the smallest size.
fn split(word: &str, room: f32) -> String {
    let width = name_width(word);
    let (a, b) = word
        .char_indices()
        .skip(1)
        .map(|(i, _)| word.split_at(i))
        .min_by_key(|(a, b)| {
            let (left, right) = (name_width(a), name_width(b));
            let root = matches!(
                *b,
                "ball"
                    | "bolt"
                    | "board"
                    | "break"
                    | "dart"
                    | "draft"
                    | "fall"
                    | "head"
                    | "storm"
                    | "shot"
            ) || b.starts_with(char::is_uppercase);
            (
                right > room,
                left > room && width <= room * 2.,
                !root,
                (left - right).abs() as u32,
            )
        })
        .unwrap_or((word, ""));
    format!("{}\n{b}", clip(a, room))
}

fn shorten<'a>(
    name: &str,
    room: f32,
    others: impl Iterator<Item = &'a str> + Clone,
) -> Option<String> {
    if name_width(name) <= room && !name.trim().is_empty() {
        return Some(name.to_owned());
    }
    if let Some((a, b)) = name
        .match_indices(' ')
        .map(|(i, _)| (&name[..i], &name[i + 1..]))
        .filter(|(a, b)| {
            [a, b]
                .iter()
                .all(|s| name_width(s) <= room && !s.trim().is_empty())
        })
        .min_by_key(|(a, b)| (name_width(a) - name_width(b)).abs() as u32)
    {
        return Some(format!("{a}\n{b}"));
    }
    let keys: Vec<_> = name.split_whitespace().filter(|w| telling(w)).collect();
    let first = *keys.first()?;
    if keys.len() == 1 {
        return Some(if name_width(first) <= room {
            first.to_owned()
        } else {
            split(first, room)
        });
    }
    // "Big Red Fire Ball" and "Big Ice Fire Ball" may have no unique
    // words. Use the first pair that no other shortcut contains.
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            if !others.clone().any(|s| {
                let mut words = s.split_whitespace();
                words.any(|w| w.eq_ignore_ascii_case(a)) && words.any(|w| w.eq_ignore_ascii_case(b))
            }) {
                return Some(format!("{}\n{}", clip(a, room), clip(b, room)));
            }
        }
    }
    Some(format!(
        "{}\n{}",
        clip(first, room),
        clip(keys.last()?, room)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_names_keep_the_telling_words() {
        let short = |s| shorten(s, 41., ["Storm Dart", "Ball of Fire"].into_iter());
        for s in ["Up!", "Over", "Of THE!", "雨の嵐", "Ice", " · › "] {
            assert_eq!(short(s).as_deref(), Some(s));
        }
        assert_eq!(short("Over and Under the"), None);
        for (input, expected) in [
            ("Down Under", "Down\nUnder"),
            ("Sandfall", "Sand\nfall"),
            ("Updraft", "Up\ndraft"),
            ("Eye of the Storm", "Eye\nStorm"),
            ("Steam Engine", "Steam\nEngine"),
            ("Ball of Fire 2", "Ball of\nFire 2"),
        ] {
            assert_eq!(short(input).unwrap(), expected);
        }
        for name in [
            "éclairs du ciel",
            "WWWWWWWWWWWWWWWWWWWW",
            "水と雷の嵐",
            "Fire through the Ice",
        ] {
            let text = short(name).unwrap();
            assert!((1..=2).contains(&text.lines().count()), "{text}");
            assert!(
                text.lines().all(|s| !s.is_empty() && name_width(s) <= 41.),
                "{text}"
            );
        }
    }

    #[test]
    fn similar_custom_and_generated_names_stay_distinct() {
        let names = [
            "Big Red Fire Ball",
            "Big Ice Fire Ball",
            "Big Red Ice Ball",
            "Lightningstorm",
            "Lightningbolt",
            "Water Liquid · Size",
            "Acid Liquid",
        ];
        for room in [40.6, 54.7] {
            let labels = shortcuts(names, [true, true, true, true, true, false, false], room);
            assert_eq!(
                labels
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                SLOTS,
                "{labels:?}"
            );
            assert_eq!(labels[5], "Water\nLiquid");
            assert!(
                labels[3].ends_with("storm") && labels[4].ends_with("bolt"),
                "{labels:?}"
            );
            let upgrades = [
                "Fire Ball · Size",
                "Fire Ball · Power",
                "Water Ball · Size",
                "Stone Brush · Size",
                "Ice Brush · Size",
                "Storm",
                "Storm Dart",
            ];
            let tiles = shortcuts(upgrades, [false; SLOTS], room);
            assert!(tiles[0].ends_with("\nSize") && tiles[1].ends_with("\nPower"));
            assert_eq!(
                tiles
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                SLOTS
            );
            for tile in labels.iter().chain(&tiles) {
                assert!(tile.lines().all(|s| name_width(s) <= room), "{tile}");
            }
        }
    }
}

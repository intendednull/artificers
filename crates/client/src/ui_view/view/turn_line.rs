//! Space for the turn name after its clock and any lava warning have been set aside.
use super::casting;

// Jacquard 12 advances in units of 1/21 em, from the bundled font's hmtx table.
// The body font uses the same measurements as the spell shortcuts.
fn heading_advance(c: char) -> u32 {
    match c {
        '\'' | ',' | '.' | ':' | ';' | '`' | '|' | '’' | '·' => 3,
        '1' => 4,
        ' ' | '!' | '[' | ']' | 'i' | 'j' | 'l' => 5,
        '"' | '(' | ')' | '3' | '5' | '6' | '9' | '?' | 'f' | 't' | '{' | '}' => 6,
        '-' | '/' | '0' | '2' | '8' | '\\' | 'c' => 7,
        '$' | '*' | '4' | '7' | '<' | '>' | 'd' | 'e' | 'r' | 's' | '~' => 8,
        '+' | '=' | '^' | 'a' | 'b' | 'g' | 'h' | 'k' | 'o' | 'q' | 'z' => 9,
        '_' | 'n' | 'p' | 'v' | 'x' | 'y' => 10,
        '%' | 'D' | 'u' | '…' => 11,
        'C' | 'E' | 'I' | 'J' | 'Z' => 12,
        '&' | 'G' | 'L' | 'P' | 'S' => 13,
        '#' | 'A' | 'B' | 'F' | 'H' | 'N' | 'O' | 'T' | 'V' | 'X' | 'Y' | 'm' | 'w' | '—' => 14,
        '@' | 'K' | 'M' | 'Q' | 'R' | 'U' | 'W' => 15,
        _ => 21,
    }
}

/// Keep the mode or possessive and, for hot seats, the distinguishing number.
pub(super) fn fit(text: String, heading: bool, room: f32) -> (String, f32, f32) {
    let width = |s: &str, px: f32| {
        let em = if heading {
            s.chars().map(heading_advance).sum::<u32>() as f32 / 21.
        } else {
            casting::name_width(s) / 11.
        };
        (em * px).ceil()
    };
    let (normal, small) = if heading { (20., 16.) } else { (12., 11.) };
    let px = if text.chars().count() > 16 || width(&text, normal) > room {
        small
    } else {
        normal
    };
    let w = width(&text, px);
    if w <= room {
        return (text, px, w);
    }
    let prefix = if text.starts_with("Watching · ") {
        "Watching · "
    } else {
        ""
    };
    let rest = &text[prefix.len()..];
    let name = rest
        .strip_suffix("'s Turn")
        .or_else(|| rest.strip_suffix("’s retreat"))
        .unwrap_or(rest);
    let stem = name
        .rsplit_once(' ')
        .filter(|(_, tail)| !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()))
        .map_or(name, |(stem, _)| stem);
    let suffix = &rest[stem.len()..];
    for (end, _) in stem.char_indices().rev() {
        let short = format!("{prefix}{}…{suffix}", stem[..end].trim_end());
        let w = width(&short, px);
        if w <= room {
            return (short, px, w);
        }
    }
    ("…".into(), px, width("…", px))
}

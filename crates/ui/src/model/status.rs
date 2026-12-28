//! What a friend is doing, in one word with a small sign: the only place where the words, the
//! signs and the full sentences stand. The party window, the party banner and the Lab draw them.
//! Signs drawn for Artificers by Claude Opus 5.6 after the Lab's own stations, MIT OR Apache-2.0.
use proto::{PartyMember, Presence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Lab,
    Anvil,
    Mirror,
    Maps,
    Practice,
    Lobby,
    Match,
    Watching,
    Waiting,
    /// Between the end of a match and the way back: free, unlike somebody in a match.
    Summary,
    Away,
    Offline,
}

pub struct Entry {
    pub status: Status,
    pub word: &'static str,
    /// What follows the name in the full sentence.
    pub does: &'static str,
    /// `#` for a lit pixel.
    pub sign: [&'static str; 9],
}

const HOURGLASS: [&str; 9] = [
    "#########",
    ".#.....#.",
    ".#######.",
    "..#####..",
    "...###...",
    "..#.#.#..",
    ".#..#..#.",
    ".#.###.#.",
    "#########",
];

#[rustfmt::skip]
pub const TABLE: [Entry; 12] = [
    Entry { status: Status::Lab, word: "Lab", does: "is in the Lab", sign: [
        "..#####..",
        "...#.#...",
        "...#.#...",
        "..##.##..",
        "..#...#..",
        ".##...##.",
        ".#######.",
        "#########",
        "#########",
    ]},
    Entry { status: Status::Anvil, word: "Anvil", does: "is at the Anvil", sign: [
        ".........",
        "..#######",
        "#########",
        ".########",
        "...#####.",
        "....###..",
        "....###..",
        "..#######",
        "..#######",
    ]},
    Entry { status: Status::Mirror, word: "Mirror", does: "is at the Mirror", sign: [
        "...###...",
        "..#...#..",
        ".#..##.#.",
        ".#.##..#.",
        ".#.....#.",
        "..#...#..",
        "...###...",
        "....#....",
        "..#####..",
    ]},
    Entry { status: Status::Maps, word: "Maps", does: "is working on a map", sign: [
        "..#####..",
        ".#..#..#.",
        "#..#.#..#",
        "#..#.#..#",
        "#########",
        "#..#.#..#",
        "#..#.#..#",
        ".#..#..#.",
        "..#####..",
    ]},
    Entry { status: Status::Practice, word: "Practice", does: "is in Practice", sign: [
        "...###...",
        "...###...",
        "....#....",
        "#########",
        "#..###..#",
        "...###...",
        "....#....",
        "....#....",
        "..#####..",
    ]},
    Entry { status: Status::Lobby, word: "Lobby", does: "is in a lobby", sign: [
        "..#####..",
        ".#.....#.",
        "#...#...#",
        "#..###..#",
        "#.#####.#",
        "#..###..#",
        "#...#...#",
        "##.....##",
        "#########",
    ]},
    Entry { status: Status::Match, word: "Match", does: "is in a match", sign: [
        "#.......#",
        "##.....##",
        ".##...##.",
        "..##.##..",
        "...###...",
        "#.##.##.#",
        ".##...##.",
        "####.####",
        "#..#.#..#",
    ]},
    Entry { status: Status::Watching, word: "Watching", does: "is watching a match", sign: [
        ".........",
        "..#####..",
        ".#.....#.",
        "#..###..#",
        "#..###..#",
        "#..###..#",
        ".#.....#.",
        "..#####..",
        ".........",
    ]},
    Entry { status: Status::Waiting, word: "Waiting", does: "is waiting for a place in the Lab", sign: HOURGLASS },
    Entry { status: Status::Summary, word: "Waiting", does: "is reading the summary of a match", sign: HOURGLASS },
    Entry { status: Status::Away, word: "Away", does: "is away", sign: [
        "...####..",
        "..###....",
        ".###.....",
        ".###.....",
        ".###.....",
        ".####....",
        "..####..#",
        "...#####.",
        ".........",
    ]},
    Entry { status: Status::Offline, word: "Offline", does: "is offline", sign: [
        "..#####..",
        ".#....##.",
        "#....##.#",
        "#...##..#",
        "#..##...#",
        "#.##....#",
        "###.....#",
        ".#.....#.",
        "..#####..",
    ]},
];

impl Status {
    pub fn of(m: &PartyMember) -> Self {
        if !m.online {
            return Self::Offline;
        }
        match m.presence {
            Presence::InLab => Self::Lab,
            Presence::AtStation(Presence::STATION_SIMULATOR) => Self::Lobby,
            Presence::AtStation(Presence::STATION_CRAFTING) => Self::Anvil,
            Presence::AtStation(Presence::STATION_CUSTOMIZE) => Self::Mirror,
            Presence::AtStation(_) => Self::Maps,
            Presence::InPractice => Self::Practice,
            Presence::InMatch => Self::Match,
            Presence::Watching => Self::Watching,
            Presence::ReadingSummary => Self::Summary,
            Presence::Away => Self::Away,
        }
    }

    pub fn entry(self) -> &'static Entry {
        // The table is in the order of the enum; a test holds it to that.
        &TABLE[self as usize]
    }

    pub fn word(self) -> &'static str {
        self.entry().word
    }

    /// "Mara is in a match"
    pub fn sentence(self, name: &str) -> String {
        format!("{name} {}", self.entry().does)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_one_word_and_one_clear_sign_for_everything() {
        for (i, e) in TABLE.iter().enumerate() {
            assert_eq!(e.status as usize, i);
            assert_eq!(e.status.word(), e.word);
            assert!(e.word.chars().all(char::is_alphabetic), "{}", e.word);
            assert!(e.sign.iter().all(|r| r.len() == 9), "{}", e.word);
            for o in &TABLE[..i] {
                let apart: usize = (e.sign.iter().zip(&o.sign))
                    .map(|(a, b)| a.bytes().zip(b.bytes()).filter(|(a, b)| a != b).count())
                    .sum();
                assert_eq!(e.word == o.word, apart == 0, "{} {}", e.word, o.word);
                assert!(apart == 0 || apart >= 14, "{} {}: {apart}", e.word, o.word);
            }
        }
        assert_eq!(Status::Match.sentence("Mara"), "Mara is in a match");
    }
}

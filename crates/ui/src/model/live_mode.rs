//! The two ways to play a Live Trial: their names, what the player reads about them, and the only
//! two places that read or write which one a room plays.
use sim::{LiveRules, MatchConfig, MatchMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveMode {
    /// The last one standing wins.
    Standing,
    /// Whoever knocks out the leader takes one of their lives.
    Crown,
}

pub struct Words {
    pub mode: LiveMode,
    /// Stands on buttons, in the lobby and on the HUD: at most 12 letters.
    pub name: &'static str,
    /// One honest line, whole on a small phone.
    pub line: &'static str,
}

pub const WORDS: [Words; 2] = [
    Words {
        mode: LiveMode::Standing,
        name: "Live Trial",
        line: "All at once. 4 lives, the last one standing wins.",
    },
    Words {
        mode: LiveMode::Crown,
        // A placeholder until the name is chosen. This is the only place to change it.
        name: "Crown Chase",
        line: "3 lives. From 3 players on, knock out the leader to take one.",
    },
];

impl LiveMode {
    pub fn words(self) -> &'static Words {
        &WORDS[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.words().name
    }

    /// `None` for a room that plays in turns.
    pub fn of(config: &MatchConfig) -> Option<Self> {
        (config.mode == MatchMode::Live).then_some(match config.live_rules {
            LiveRules::Standard => Self::Standing,
            LiveRules::Leader => Self::Crown,
        })
    }

    pub fn set(self, config: &mut MatchConfig) {
        config.mode = MatchMode::Live;
        config.live_rules = match self {
            Self::Standing => LiveRules::Standard,
            Self::Crown => LiveRules::Leader,
        };
    }

    pub fn by_name(name: &str) -> Option<Self> {
        WORDS.iter().find(|w| w.name == name).map(|w| w.mode)
    }
}

/// Lives at the start, and the most anyone can have.
pub fn lives(config: &MatchConfig) -> u8 {
    config.live_rules.lives()
}

/// The line under an option of the two lists that choose how a room plays.
pub fn note(select: &str, option: &str) -> Option<&'static str> {
    if !matches!(select, "select.create.mode" | "select.lobby.play_style") {
        return None;
    }
    if let Some(mode) = LiveMode::by_name(option) {
        return Some(mode.words().line);
    }
    Some(match option {
        "Turn-Based" => "One Artificer acts at a time, then a short retreat.",
        "Quick Duel (1v1)" => "In turns, one against one.",
        "Squad Skirmish (2v2)" => "In turns, two teams of two.",
        "Arcane Party (FFA)" => "In turns, everyone for themselves.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_lines_fit_a_small_phone() {
        for (i, w) in WORDS.iter().enumerate() {
            assert_eq!(w.mode as usize, i);
            assert_eq!(LiveMode::by_name(w.name), Some(w.mode));
            assert!(w.name.chars().count() <= 12, "{}", w.name);
            assert!(w.line.chars().count() <= 64, "{}", w.line);
            // What the line says about lives is what the rules give.
            let mut config = MatchConfig::duel();
            assert_eq!(LiveMode::of(&config), None);
            w.mode.set(&mut config);
            assert_eq!(LiveMode::of(&config), Some(w.mode));
            let says = format!("{} lives", lives(&config));
            assert!(w.line.contains(&says), "{}: {says}", w.line);
            assert_eq!(w.line.contains("take one"), config.live_rules.steals());
        }
    }
}

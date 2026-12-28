//! The web form owns the draft. This module passes only a fixed location,
//! the layout, how the match beside it is played and whether the match is paused meanwhile, and observes whether the form still has the input focus.
use ui::model::{Modal, Screen};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/feedback.js")]
extern "C" {
    #[wasm_bindgen(js_name = openFeedback)]
    fn open_feedback(area: &str, touch: bool, paused: bool, play: &str, play_name: &str) -> bool;
    #[wasm_bindgen(js_name = feedbackActive)]
    pub fn active() -> bool;
}

pub fn show(model: &mut ui::UiModel) {
    let area = match model.screen() {
        Screen::Title => "lab",
        Screen::Spellcraft => "spellcraft",
        Screen::PixelWardrobe => "wardrobe",
        Screen::WorldCanvas => "canvas",
        Screen::LobbyRoom => "lobby",
        Screen::Replay => "replay",
        Screen::Match { .. } if model.modals().last() == Some(&Modal::PostMatch) => "results",
        Screen::Match { sandbox: true } => "practice",
        Screen::Match { sandbox: false } => "match",
    };
    let touch = model.layout() == ui::LayoutMode::CompactTouch;
    let paused = matches!(area, "match" | "practice")
        && crate::play::with_net(|n| n.pauses_here()).unwrap_or(false);
    let config = matches!(area, "lobby" | "match" | "results")
        .then(|| crate::play::with_net(|n| n.session.lobby().map(|l| l.config.clone())))
        .flatten()
        .flatten();
    let (play, name) = config.map_or(("", ""), |c| play(&c));
    model.set_feedback_active(open_feedback(area, touch, paused, play, name));
}

/// The key a report keeps, and the words its writer reads before sending it.
fn play(config: &sim::MatchConfig) -> (&'static str, &'static str) {
    match (config.mode, config.live_rules) {
        (sim::MatchMode::Live, sim::LiveRules::Standard) => ("live_standard", "Live Trial"),
        (sim::MatchMode::Live, sim::LiveRules::Leader) => ("live_leader", LEADER_NAME),
        _ => ("turns", "Turn-Based"),
    }
}

/// Stands in until the lobby's own name for these rules is on this branch.
const LEADER_NAME: &str = "Live Trial, second mode";

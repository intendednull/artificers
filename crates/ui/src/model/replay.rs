//! Replay Viewer UI model, transport controls, timeline scrubbing & Cast Log (`Replay-2`,
//! `docs/handoff/replays-and-inspect-spec.md` §2, §6–§7, §10).
//!
//! Pure data and transitions only: no Bevy, no I/O, no wall clocks. The shell (`ClientSim` in
//! `crates/client/src/replay.rs` or `ScriptedSim` in `crates/ui/src/shell.rs`) drives the
//! deterministic [`proto::replay_player::ReplayPlayer`] and feeds [`ReplayFacts`] back via
//! [`UiAction::ReplayFacts`].

use crate::ids::{self, QaId};
use crate::{
    CastLogEntry, CastLogFilter, PostMatchFacts, ReplayFacts, ReplayOp, Role, UiEffect, UiNode,
};

use super::{Modal, NodeExt, Screen, UiModel, View};

/// §2 hard cap on stored Cast Log lines: oldest ordinary lines are dropped first; highlights
/// (knockouts, Ultimates, 3+ explosion chains) are always preserved up to the cap.
pub const MAX_CAST_LOG_ENTRIES: usize = 4_096;

/// Timeline slider percentage steps (`0%`, `10%`, …, `100%`).
const TIMELINE_STEPS: [&str; 11] = [
    "0%", "10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%", "100%",
];

/// Replay viewer and Post-Match Cast Log state stored on [`UiModel`].
#[derive(Clone, Debug)]
pub struct ReplayState {
    /// Currently inside the Replay Viewer (`Screen::Replay`).
    pub active: bool,
    /// Whether the shell holds a recorded match replay available for Watch / Export.
    pub has_latest_replay: bool,
    pub has_local_recording: bool,
    pub(super) allow_files: bool,
    /// Cast Log recorded during the most recent match (survives into `Modal::PostMatch`; cleared
    /// when a new match starts, §2).
    pub post_cast_log: Vec<CastLogEntry>,
    /// Live playback facts pushed by the replay player.
    pub facts: ReplayFacts,
    /// Whether the non-modal Cast Log overlay is open in `Screen::Replay`.
    pub show_cast_log: bool,
    pub show_builds: bool,
    /// Active Cast Log filter (`All | Highlights | Me`, §2).
    pub log_filter: CastLogFilter,
}

impl Default for ReplayState {
    fn default() -> Self {
        Self {
            active: false,
            has_latest_replay: false,
            has_local_recording: false,
            allow_files: true,
            post_cast_log: Vec::new(),
            facts: ReplayFacts::default(),
            show_cast_log: false,
            show_builds: false,
            log_filter: CastLogFilter::All,
        }
    }
}

/// Appends `entry` into a §2 bounded Cast Log (`<= 4_096` lines). When full, drops the oldest
/// non-highlight entry so highlights (knockouts, Ultimates, 3+ chains) are preserved.
pub fn push_bounded_cast_log(entries: &mut Vec<CastLogEntry>, entry: CastLogEntry) {
    if entries.len() >= MAX_CAST_LOG_ENTRIES {
        if let Some(idx) = entries.iter().position(|e| !e.is_highlight()) {
            entries.remove(idx);
        } else if entry.is_highlight() {
            // All 4,096 slots are already highlights; drop the oldest to keep bounded memory.
            entries.remove(0);
        } else {
            return;
        }
    }
    entries.push(entry);
}

/// Formats `tick` at 60 Hz as `m:ss`.
pub fn format_tick_mmss(tick: u32) -> String {
    let total_secs = tick / sim::TICKS_PER_SECOND;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

/// Computes the nearest 10%-bucket label (`"0%"`..=`"100%"`) for `SLIDER_REPLAY_TIMELINE`.
pub fn timeline_bucket_label(current_tick: u32, total_ticks: u32) -> &'static str {
    if total_ticks == 0 {
        return TIMELINE_STEPS[0];
    }
    let clamped = current_tick.min(total_ticks);
    let pct = ((u64::from(clamped) * 100 + u64::from(total_ticks) / 2) / u64::from(total_ticks))
        .min(100) as usize;
    let idx = ((pct + 5) / 10).min(TIMELINE_STEPS.len() - 1);
    TIMELINE_STEPS[idx]
}

/// Parses a `"NN%"` timeline option into a target tick within `0..=total_ticks`.
pub fn parse_timeline_target(option: &str, total_ticks: u32) -> Option<u32> {
    let pct: u64 = option.trim().strip_suffix('%')?.parse().ok()?;
    if pct > 100 {
        return None;
    }
    Some(((u64::from(total_ticks) * pct) / 100) as u32)
}

const CAST_TIP: &str = "Direct damage comes from hits, blasts and lightning. The total includes indirect damage to others across all scores. Pools and burning can count even when no single cast is known. Only hits linked to a cast appear on its line.";

/// The explanation of the log. In turns everybody's knockouts stand on a line, except those of a Swift spell.
fn cast_tip(knockout_without_line: bool) -> String {
    let swift = " A Swift spell has no line here. Its knockout counts in the scores.";
    format!(
        "{CAST_TIP}{}",
        if knockout_without_line { swift } else { "" }
    )
}

/// The total includes hits already on cast lines, regardless of filter. Keep it outside
/// the list so it never names a caster or displaces a cast.
fn log_heading(title: &str, indirect: u32, layout: crate::LayoutMode) -> String {
    if indirect == 0 {
        return title.to_owned();
    }
    let mut heading = format!("{title} · {indirect} indirect in scores");
    if layout == crate::LayoutMode::CompactTouch {
        heading.push_str("\nPools and burning can count without a known cast.");
    }
    heading
}

fn matching_casts(
    entries: &[CastLogEntry],
    filter: CastLogFilter,
    limit: usize,
) -> Vec<&CastLogEntry> {
    let mut rows: Vec<_> = entries
        .iter()
        .rev()
        .filter(|e| filter.matches(e))
        .take(limit.max(1))
        .collect();
    rows.reverse();
    rows
}

impl ReplayState {
    fn played_casts(&self) -> &[CastLogEntry] {
        let f = &self.facts;
        let end = if f.finished {
            f.cast_log.len()
        } else {
            f.cast_log.partition_point(|e| e.tick <= f.current_tick)
        };
        &f.cast_log[..end]
    }

    /// Fit the same entries the panel announces without parsing names as results.
    pub fn visible_casts(&self) -> Vec<&CastLogEntry> {
        if self.show_builds || !self.show_cast_log || self.facts.incompatible_reason.is_some() {
            return Vec::new();
        }
        matching_casts(self.played_casts(), self.log_filter, 24)
    }
}

/// Formats filtered Cast Log entries as newline-separated readable lines (showing the newest
/// `max_lines` entries in chronological order so panels remain crisp and bounded).
pub fn format_cast_log_panel(
    entries: &[CastLogEntry],
    filter: CastLogFilter,
    max_lines: usize,
) -> String {
    let matching = matching_casts(entries, filter, max_lines);
    if matching.is_empty() {
        return if entries.is_empty() {
            "No casts recorded in this match.".to_owned()
        } else {
            format!("No casts match filter ({}).", filter.label())
        };
    }
    matching
        .iter()
        .map(|e| e.format_line())
        .collect::<Vec<_>>()
        .join("\n")
}

impl UiModel {
    /// Platforms without a native file chooser retain code import and export.
    pub fn set_replay_file_support(&mut self, supported: bool) {
        if self.replay.allow_files != supported {
            self.replay.allow_files = supported;
            self.bump_view();
        }
    }

    /// Read access to the replay state (for Bevy view styling and tests).
    pub fn replay_state(&self) -> &ReplayState {
        &self.replay
    }

    /// Called when a match ends and `Modal::PostMatch` opens.
    pub(super) fn replay_on_match_over(&mut self, facts: &PostMatchFacts) {
        self.replay.post_cast_log.clear();
        for entry in &facts.cast_log {
            push_bounded_cast_log(&mut self.replay.post_cast_log, entry.clone());
        }
        self.replay.has_latest_replay = facts.has_replay;
        self.replay.has_local_recording = facts.has_replay;
    }

    /// Clears the previous match's Cast Log when a fresh match begins (§2).
    pub(super) fn replay_on_match_start(&mut self) {
        self.replay.post_cast_log.clear();
        self.replay.log_filter = CastLogFilter::All;
    }

    /// Receives live replay playback facts from the shell.
    pub(super) fn replay_facts_updated(&mut self, mut facts: ReplayFacts) {
        if !self.replay.active {
            self.replay.show_cast_log = facts.incompatible_reason.is_some();
            self.replay.show_builds = false;
            self.replay.log_filter = CastLogFilter::All;
        } else if facts.builds.is_empty() {
            facts.builds = std::mem::take(&mut self.replay.facts.builds);
        }
        self.replay.facts = facts;
        self.replay.active = true;
        self.replay.has_latest_replay = true;
        if self.modals.last() == Some(&Modal::ImportCode) {
            self.close(Modal::ImportCode);
            self.import.1.clear();
            self.clear_import_errs();
        }
        self.screen = Screen::Replay;
    }

    /// Opens `Modal::ShareCode` with an exported `arrp1.<base64url>` replay code.
    pub(super) fn replay_exported(&mut self, code: String) {
        self.share_too_long = false;
        self.open_share(code);
    }

    /// Surfaces a replay import validation failure on `err.import.invalid_replay` (UI-3).
    pub(super) fn replay_import_failed(&mut self, msg: String) {
        if self.modals.last() == Some(&Modal::ImportCode) {
            self.clear_import_errs();
            self.reject(ids::ERR_IMPORT_INVALID_REPLAY, msg);
        } else {
            self.toast(ids::TOAST_REPLAY_NOTICE, &msg);
        }
    }

    /// Adds the Post-Match Cast Log panel and Watch / Export Replay buttons to `Modal::PostMatch`.
    pub(super) fn view_post_match_replay(&self, v: &mut View) {
        if self.hud.result_only {
            return;
        }
        // The replay still kept is that of the match before. It would leave the one that goes on.
        let ready = self.replay.has_latest_replay && !self.hud.continuing;
        // Whoever gave up gets the log with the result. Until then it said that nobody had cast.
        if !self.hud.continuing {
            // The panel scrolls, so show the whole log rather than hiding early casts/highlights.
            let log_text =
                format_cast_log_panel(&self.replay.post_cast_log, CastLogFilter::All, usize::MAX);
            let count = self.replay.post_cast_log.len();
            let indirect = self
                .hud
                .post
                .iter()
                .flat_map(|p| &p.rows)
                .fold(0u32, |n, row| n.saturating_add(row.env_damage));
            let title = log_heading(&format!("Cast Log ({count})"), indirect, self.layout);
            let scores = (self.hud.post.iter().flat_map(|p| &p.rows)).map(|r| u32::from(r.kos));
            let lines =
                (self.replay.post_cast_log.iter()).filter(|e| e.seat != CastLogEntry::STORM);
            let lines = lines.map(|e| u32::from(e.knockouts));
            let turns =
                (self.room.as_ref()).is_none_or(|r| r.lobby.config.mode != sim::MatchMode::Live);
            let missing = turns && scores.sum::<u32>() > lines.sum::<u32>();
            v.put(
                ids::PANEL_POST_CAST_LOG,
                UiNode::new(Role::Panel, title)
                    .val(log_text)
                    .tip(cast_tip(missing)),
            );
        }
        v.put(
            ids::BTN_POST_WATCH_REPLAY,
            UiNode::new(Role::Button, "Watch Replay")
                .on(ready)
                .tip("Watch this match again and jump between turns."),
        );
        v.put(
            ids::BTN_POST_EXPORT_REPLAY,
            UiNode::new(Role::Button, "Export Replay")
                .on(ready && self.room.as_ref().is_none_or(|r| r.lobby.config.phase_ticks.action.is_some()))
                .tip("Export includes names, builds, artwork and the arena. Unlimited matches stay local."),
        );
    }

    /// Handles Replay-2 buttons inside `Modal::PostMatch`. Returns `None` if `id` belongs to
    /// `hud_modal_click`.
    pub(super) fn post_match_replay_click(&mut self, id: &QaId) -> Option<Vec<UiEffect>> {
        match id.as_str() {
            "btn.post.watch_replay" => {
                let mut out = self.go_title();
                self.modals.clear();
                self.errs.clear();
                self.pending = None;
                self.hud = super::HudState::default();
                self.replay.active = true;
                self.replay.show_cast_log = false;
                self.replay.show_builds = false;
                self.replay.log_filter = CastLogFilter::All;
                self.replay.facts = ReplayFacts {
                    cast_log: self.replay.post_cast_log.clone(),
                    ..ReplayFacts::default()
                };
                self.screen = Screen::Replay;
                out.push(UiEffect::Replay(ReplayOp::OpenLatest));
                Some(out)
            }
            "btn.post.export_replay" => Some(vec![UiEffect::Replay(ReplayOp::ExportLatest)]),
            _ => None,
        }
    }

    /// Emits all visible nodes of `Screen::Replay`.
    pub(super) fn view_replay(&self, v: &mut View) {
        let f = &self.replay.facts;
        let playable = f.incompatible_reason.is_none();
        let title = if f.map_title.is_empty() {
            "Match Replay"
        } else {
            f.map_title.as_str()
        };
        let status = if let Some(reason) = &f.incompatible_reason {
            reason.clone()
        } else {
            let hash_tag = if let Some(mismatch) = &f.hash_mismatch {
                format!(" · {mismatch}")
            } else if let Some(target) = f.seeking {
                format!(" · Seeking {}", format_tick_mmss(target))
            } else if f.finished {
                if f.hash_verified {
                    " · Verified".to_owned()
                } else {
                    " · Finished".to_owned()
                }
            } else if f.paused {
                " · Paused".to_owned()
            } else {
                String::new()
            };
            format!(
                "{} / {} · {}{}",
                format_tick_mmss(f.current_tick),
                format_tick_mmss(f.total_ticks),
                f.speed.label(),
                hash_tag
            )
        };
        let title = if !playable {
            format!("{} · {} rounds", title, f.current_round)
        } else if let Some(last) = f
            .cast_log
            .last()
            .filter(|e| e.turn == f.current_turn && e.tick <= f.current_tick)
        {
            format!("{} · {}", last.caster, last.spell_name)
        } else {
            format!("{} · Turn {}", title, f.current_turn.saturating_add(1))
        };
        let heading = if title.chars().count() > 44 {
            format!("{}…", title.chars().take(43).collect::<String>())
        } else {
            title
        };
        let (heading, status) = match f.winner.as_ref().filter(|_| playable && f.finished) {
            // A phone's bar has room for the winner alone.
            Some(won) => match &f.why {
                Some(why) if self.layout == crate::LayoutMode::Desktop => {
                    (won.clone(), format!("{why}\n{status}"))
                }
                // One name fits there, with its number. A whole team is cut.
                _ if won.chars().count() > 28 => {
                    let start: String = won.chars().take(27).collect();
                    (format!("{}…", start.trim_end()), status)
                }
                _ => (won.clone(), status),
            },
            None => (heading, status),
        };
        v.put(
            ids::READOUT_REPLAY_STATUS,
            UiNode::new(Role::Readout, heading)
                .val(status)
                // The winner is drawn brighter than what was cast last.
                .sel(playable && f.finished && f.winner.is_some()),
        );
        if !playable {
            v.put(
                ids::BTN_REPLAY_TOGGLE_LOG,
                UiNode::new(Role::Toggle, "Summary").sel(!self.replay.show_builds),
            );
            v.put(
                ids::BTN_REPLAY_BUILDS,
                UiNode::new(Role::Toggle, "Builds").sel(self.replay.show_builds),
            );
            v.put(
                ids::BTN_REPLAY_EXIT,
                UiNode::new(Role::Button, "Exit Replay"),
            );
            let panel = if self.replay.show_builds {
                UiNode::new(Role::Panel, "Spellbooks").val(f.builds.clone())
            } else {
                UiNode::new(Role::Panel, "Match summary").val(f.archive_summary.clone())
            };
            v.put(ids::PANEL_REPLAY_CAST_LOG, panel);
            return;
        }
        v.put(ids::BTN_REPLAY_MOMENT, UiNode::new(Role::Button, "Highlight")
            .on(playable)
            .tip("Replay the next knockout, chain reaction or Ultimate from two seconds earlier (H)."));
        v.put(
            ids::BTN_REPLAY_BUILDS,
            UiNode::new(Role::Toggle, "Builds")
                .sel(self.replay.show_builds)
                .tip("Inspect each player's seven recipes (B)."),
        );

        // Transport controls.
        let play_label = if f.finished {
            "Replay"
        } else if f.paused {
            "Play"
        } else {
            "Pause"
        };
        v.put(
            ids::BTN_REPLAY_PLAY_PAUSE,
            UiNode::new(Role::Button, play_label)
                .on(playable)
                .sel(f.paused)
                .tip("Play or pause replay playback (Space)"),
        );
        v.put(
            ids::BTN_REPLAY_SPEED,
            UiNode::new(Role::Button, "Speed")
                .val(f.speed.label())
                .on(playable)
                .tip("Change speed from 0.25× to 4× (F)"),
        );
        v.put(
            ids::BTN_REPLAY_PREV_TURN,
            UiNode::new(Role::Button, "< Turn")
                .on(playable)
                .tip("Step back to the previous turn (Left Arrow)"),
        );
        v.put(
            ids::BTN_REPLAY_NEXT_TURN,
            UiNode::new(Role::Button, "Turn >")
                .on(playable)
                .tip("Step forward to the next turn (Right Arrow)"),
        );
        v.put(
            ids::SLIDER_REPLAY_TIMELINE,
            UiNode::new(Role::Slider, "Timeline")
                .val(timeline_bucket_label(f.current_tick, f.total_ticks))
                .on(playable)
                .tip("Jump to a point in the match"),
        );
        v.put(
            ids::BTN_REPLAY_RESTART,
            UiNode::new(Role::Button, "Restart")
                .on(playable)
                .tip("Jump back to tick 0"),
        );

        // Cast Log overlay controls.
        v.put(
            ids::BTN_REPLAY_TOGGLE_LOG,
            UiNode::new(Role::Toggle, "Cast Log")
                .sel(self.replay.show_cast_log)
                .tip("Show or hide the non-modal Cast Log panel (L)"),
        );
        if self.replay.show_builds {
            v.put(
                ids::PANEL_REPLAY_CAST_LOG,
                UiNode::new(Role::Panel, "Spellbooks").val(f.builds.clone()),
            );
        } else if self.replay.show_cast_log {
            v.put(
                ids::BTN_REPLAY_LOG_FILTER,
                UiNode::new(Role::Button, "Filter")
                    .val(self.replay.log_filter.label())
                    .tip("Filter Cast Log: All / Highlights / Me"),
            );
            let visible_entries = self.replay.played_casts();
            let text = if !f.finished && visible_entries.is_empty() {
                "Waiting for the first cast".to_owned()
            } else {
                format_cast_log_panel(visible_entries, self.replay.log_filter, 24)
            };
            v.put(
                ids::PANEL_REPLAY_CAST_LOG,
                UiNode::new(
                    Role::Panel,
                    log_heading("Recent casts", f.indirect_damage, self.layout),
                )
                .val(text)
                .tip(cast_tip(f.knockout_without_line)),
            );
        }

        v.put(
            ids::BTN_REPLAY_EXPORT,
            UiNode::new(Role::Button, "Export")
                .on(self.replay.has_latest_replay && !f.local_only && f.hash_mismatch.is_none())
                .tip("Export includes names, builds, artwork and the arena. Unlimited matches stay local."),
        );
        v.put(
            ids::BTN_REPLAY_EXIT,
            UiNode::new(Role::Button, "Exit Replay")
                .tip("Leave the replay viewer and return to Title (Esc)"),
        );
    }

    pub(super) fn replay_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.replay.play_pause" => {
                if self.replay.facts.finished {
                    return vec![UiEffect::Replay(ReplayOp::Restart)];
                }
                let next_paused = !self.replay.facts.paused;
                self.replay.facts.paused = next_paused;
                vec![UiEffect::Replay(ReplayOp::SetPaused(next_paused))]
            }
            "btn.replay.speed" => {
                let next_speed = self.replay.facts.speed.next();
                self.replay.facts.speed = next_speed;
                vec![UiEffect::Replay(ReplayOp::SetSpeed(next_speed))]
            }
            "btn.replay.prev_turn" => vec![UiEffect::Replay(ReplayOp::StepTurn(-1))],
            "btn.replay.next_turn" => vec![UiEffect::Replay(ReplayOp::StepTurn(1))],
            "btn.replay.restart" => {
                self.replay.facts.current_tick = 0;
                self.replay.facts.finished = false;
                vec![UiEffect::Replay(ReplayOp::Restart)]
            }
            "btn.replay.moment" => vec![UiEffect::Replay(ReplayOp::NextMoment)],
            "btn.replay.builds" => {
                self.replay.show_cast_log = false;
                self.replay.show_builds = !self.replay.show_builds;
                Vec::new()
            }
            "btn.replay.toggle_log" => {
                self.replay.show_builds = false;
                self.replay.show_cast_log = !self.replay.show_cast_log;
                Vec::new()
            }
            "btn.replay.log_filter" => {
                self.replay.log_filter = self.replay.log_filter.next();
                Vec::new()
            }
            "btn.replay.export" => vec![UiEffect::Replay(ReplayOp::ExportLatest)],
            "btn.replay.exit" => {
                let mut out = vec![UiEffect::Replay(ReplayOp::Exit)];
                self.replay.active = false;
                self.replay.facts = ReplayFacts::default();
                out.extend(self.go_title());
                out
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn replay_select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        if id.as_str() == "slider.replay.timeline"
            && let Some(target) = parse_timeline_target(option, self.replay.facts.total_ticks)
        {
            self.replay.facts.current_tick = target;
            self.replay.facts.finished =
                self.replay.facts.total_ticks > 0 && target >= self.replay.facts.total_ticks;
            return vec![UiEffect::Replay(ReplayOp::SeekTick(target))];
        }
        Vec::new()
    }

    pub(super) fn replay_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        if id.as_str() == "slider.replay.timeline" {
            return Some(
                TIMELINE_STEPS
                    .iter()
                    .map(|&s| (s.to_owned(), true))
                    .collect(),
            );
        }
        None
    }

    pub(super) fn replay_key(&self, key: &str) -> Option<QaId> {
        let id = match key {
            "Space" => ids::BTN_REPLAY_PLAY_PAUSE,
            "KeyF" => ids::BTN_REPLAY_SPEED,
            "ArrowLeft" => ids::BTN_REPLAY_PREV_TURN,
            "ArrowRight" => ids::BTN_REPLAY_NEXT_TURN,
            "KeyL" => ids::BTN_REPLAY_TOGGLE_LOG,
            "KeyB" => ids::BTN_REPLAY_BUILDS,
            "KeyH" => ids::BTN_REPLAY_MOMENT,
            _ => return None,
        };
        Some(id.id())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::Catalog;
    use crate::ReplaySpeed;
    use crate::UiAction;
    use crate::shell::HeadlessShell;

    #[test]
    fn a_long_reason_against_a_replay_is_cut_to_what_fits() {
        let long = format!("Invalid replay. {}", "seat 3 has no name, ".repeat(40));
        for window in [true, false] {
            let mut sh = HeadlessShell::stub();
            let m = &mut sh.model;
            if window {
                m.open(Modal::ImportCode);
            }
            m.replay_import_failed(long.clone());
            let id = if window {
                ids::ERR_IMPORT_INVALID_REPLAY
            } else {
                ids::TOAST_REPLAY_NOTICE
            };
            let said = m.view().nodes[&id.id()].label.clone();
            assert!(said.starts_with("Invalid replay. seat 3") && said.ends_with('…'));
            assert!(
                said.chars().count() <= crate::model::message_limit(id.0),
                "{said}"
            );
        }
    }

    #[test]
    fn a_piece_dropped_on_oneself_is_said_plainly() {
        let mut e = sample_entry(60, 0, false, 0, 0);
        (e.damage, e.self_damage, e.crushed_self) = (120, 120, 120);
        e.indirect = Some(crate::CastIndirect {
            others: 0,
            caster: 120,
        });
        assert_eq!(e.result_suffix(), " — crushed themselves: 120");
        // The rest of what a cast did stands apart from it.
        (e.damage, e.self_damage) = (150, 134);
        e.indirect = Some(crate::CastIndirect {
            others: 6,
            caster: 124,
        });
        assert_eq!(
            e.result_suffix(),
            " — 10 direct + 6 indirect · self-hit: 10 direct + 4 indirect · crushed themselves: 120"
        );
    }

    #[test]
    fn a_cast_names_whom_it_took_a_life_from() {
        let mut e = sample_entry(60, 0, false, 1, 0);
        let plain = e.result_suffix();
        e.stolen_from = vec!["Nina".into()];
        assert_eq!(
            e.result_suffix(),
            format!("{plain} · stole a life from Nina")
        );
        e.stolen_from.push("P3 Easy Bot".into());
        assert!(
            e.result_suffix()
                .ends_with(" · stole lives from Nina and P3 Easy Bot")
        );
    }

    /// Winner and line stand in the bar when it is over, not before. A phone has room for the winner alone.
    #[test]
    fn a_finished_replay_says_who_won_and_how() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            for finished in [false, true] {
                let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
                m.set_layout(layout);
                let _ = m.update(UiAction::ReplayFacts(Box::new(ReplayFacts {
                    map_title: "Gallows Bridges".into(),
                    current_tick: 7_140,
                    total_ticks: 7_140,
                    finished,
                    winner: Some("Winner · Mara".into()),
                    why: Some("1:59 · Nina fell last".into()),
                    ..ReplayFacts::default()
                })));
                let bar = &m.view().nodes[&ids::READOUT_REPLAY_STATUS.id()].clone();
                let value = bar.value.as_deref().unwrap();
                assert_eq!(bar.label == "Winner · Mara", finished);
                let desktop = layout == crate::LayoutMode::Desktop;
                assert_eq!(
                    value.starts_with("1:59 · Nina fell last\n"),
                    finished && desktop
                );
                assert!(value.contains("1:59 / 1:59"), "{value}");
                let mut team = m.replay.facts.clone();
                let names = "P1 Sixteen letters1 & P2 Sixteen letters1";
                team.winner = Some(format!("Winner · {names}"));
                let _ = m.update(UiAction::ReplayFacts(Box::new(team)));
                let label = m.view().nodes[&ids::READOUT_REPLAY_STATUS.id()]
                    .label
                    .clone();
                assert_eq!(finished && desktop, label.contains(names), "{label}");
                assert!(desktop || label.chars().count() <= 44, "{label}");
                assert!(
                    desktop || !finished || label.chars().count() <= 28,
                    "{label}"
                );
            }
        }
    }

    fn sample_entry(tick: u32, seat: u8, ult: bool, kos: u8, chain: u16) -> CastLogEntry {
        CastLogEntry {
            tick,
            round: 1,
            turn: 1,
            seat: sim::SeatId(seat),
            caster: if seat == 0 {
                "Ignis".into()
            } else {
                "Volta".into()
            },
            slot: if ult { 5 } else { 0 },
            spell_name: if ult {
                "Cataclysm".into()
            } else {
                "Ember Bolt".into()
            },
            rune_chain: "Lob Bomb → Fire Trail".into(),
            damage: if kos > 0 { 95 } else { 24 },
            self_damage: 0,
            indirect: Some(Default::default()),
            chain,
            knockouts: kos,
            is_archived: false,
            stolen_from: Vec::new(),
            is_ultimate: ult,
            is_local: seat == 0,
            crushed_self: 0,
        }
    }

    #[test]
    fn a_log_without_victim_data_does_not_guess_a_self_hit() {
        let mut entry = sample_entry(60, 0, false, 0, 1);
        entry.indirect = None;
        let mut old = serde_json::to_value(&entry).unwrap();
        old.as_object_mut().unwrap().remove("self_damage");
        old.as_object_mut().unwrap().remove("indirect");
        old.as_object_mut().unwrap().remove("is_archived");
        let read: CastLogEntry = serde_json::from_value(old).unwrap();
        assert_eq!(read, entry);
        assert!(read.format_line().contains("24 dmg"));
    }

    #[test]
    fn cast_log_respects_4096_cap_and_preserves_highlights() {
        let mut log = Vec::new();
        // Push an early highlight at tick 10.
        push_bounded_cast_log(&mut log, sample_entry(10, 0, true, 1, 3));
        // Flood with 4,200 ordinary casts.
        for i in 0..4_200u32 {
            push_bounded_cast_log(&mut log, sample_entry(100 + i, 1, false, 0, 1));
        }
        assert_eq!(log.len(), MAX_CAST_LOG_ENTRIES);
        assert_eq!(
            log[0].tick, 10,
            "early highlight must never be evicted by ordinary lines"
        );
        assert!(log[0].is_highlight());
    }

    #[test]
    fn post_match_cast_log_shows_every_entry_including_early_highlights() {
        let entries: Vec<CastLogEntry> = std::iter::once(sample_entry(60, 0, true, 1, 3))
            .chain((1..16u32).map(|i| sample_entry(60 + i * 30, 1, false, 0, 1)))
            .collect();
        let facts = PostMatchFacts {
            gave_up: false,
            why: None,
            outcome: Some(sim::Outcome::Win(sim::TeamId(0))),
            rows: vec![],
            highlight: None,
            cast_log: entries.clone(),
            has_replay: false,
        };
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        m.screen = Screen::Match { sandbox: false };
        let _ = m.update(UiAction::MatchOver(Box::new(facts)));
        let view = m.view();
        let text = view.nodes[&ids::PANEL_POST_CAST_LOG.id()]
            .value
            .as_deref()
            .expect("cast log panel text");
        assert_eq!(text.lines().count(), entries.len());
        assert!(
            text.lines().next().unwrap().contains("Cataclysm"),
            "earliest highlight must not be hidden: {text}"
        );
    }

    #[test]
    fn phones_explain_a_wholly_indirect_score_without_inventing_a_cast() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.screen = Screen::Match { sandbox: false };
        let mut cast = sample_entry(60, 0, false, 0, 0);
        cast.damage = 0;
        let row = |name: &str, team, env_damage| crate::PostMatchRow {
            name: name.into(),
            team: sim::TeamId(team),
            survived_ticks: 120,
            damage_dealt: 0,
            env_damage,
            self_damage: 6,
            kos: 0,
            stolen: 0,
        };
        let _ = m.update(UiAction::MatchOver(Box::new(PostMatchFacts {
            gave_up: false,
            why: None,
            outcome: Some(sim::Outcome::Draw),
            rows: vec![row("Ash", 0, 70), row("Bo", 1, 36)],
            highlight: None,
            cast_log: vec![cast.clone()],
            has_replay: false,
        })));
        let view = m.view();
        let stats = view.nodes[&ids::LIST_POST_STATS.id()]
            .value
            .as_deref()
            .unwrap();
        assert!(
            stats.contains("70 damage (70 indirect)") && stats.contains("36 damage (36 indirect)")
        );
        let panel = &view.nodes[&ids::PANEL_POST_CAST_LOG.id()];
        assert!(panel.label.contains("106 indirect in scores"));
        assert!(panel.label.contains("without a known cast"));
        assert_eq!(panel.value, Some(cast.format_line()));
        assert_eq!(m.replay.post_cast_log, [cast]);
    }

    /// Only if one is really missing: then the log says why.
    #[test]
    fn the_log_explains_a_knockout_that_no_line_has() {
        let tip = |m: &UiModel, id: &QaId| {
            let view = m.view();
            view.nodes[id].tooltip.as_ref().unwrap().summary.clone()
        };
        let swift = "A Swift spell has no line here";
        let cast = |kos| sample_entry(60, 0, false, kos, 0);
        for (cast_log, missing) in [(vec![cast(1)], false), (vec![cast(0)], true)] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
            m.screen = Screen::Match { sandbox: false };
            let row = |kos| crate::PostMatchRow {
                name: "Ash".into(),
                team: sim::TeamId(0),
                survived_ticks: 60,
                damage_dealt: 0,
                env_damage: 0,
                self_damage: 0,
                kos,
                stolen: 0,
            };
            let _ = m.update(UiAction::MatchOver(Box::new(PostMatchFacts {
                gave_up: false,
                outcome: None,
                rows: vec![row(1), row(0)],
                highlight: None,
                why: None,
                cast_log,
                has_replay: false,
            })));
            let post = tip(&m, &ids::PANEL_POST_CAST_LOG.id());
            assert_eq!(post.contains(swift), missing, "{post}");
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
            let _ = m.update(UiAction::ReplayFacts(Box::new(ReplayFacts {
                knockout_without_line: missing,
                ..ReplayFacts::default()
            })));
            let _ = m.update(UiAction::Click(ids::BTN_REPLAY_TOGGLE_LOG.id()));
            let replay = tip(&m, &ids::PANEL_REPLAY_CAST_LOG.id());
            assert_eq!(replay.contains(swift), missing, "{replay}");
        }
    }

    #[test]
    fn cast_log_filters_all_highlights_and_me() {
        let entries = vec![
            sample_entry(60, 0, false, 0, 1),  // local ordinary
            sample_entry(120, 1, false, 0, 1), // enemy ordinary
            sample_entry(180, 1, true, 1, 4),  // enemy ultimate KO highlight
        ];
        let all = format_cast_log_panel(&entries, CastLogFilter::All, 10);
        assert_eq!(all.lines().count(), 3);
        let hl = format_cast_log_panel(&entries, CastLogFilter::Highlights, 10);
        assert_eq!(hl.lines().count(), 1);
        assert!(hl.contains("Cataclysm"));
        assert!(hl.contains("ULT"));
        assert!(hl.contains("4 blasts"));
        assert!(hl.contains("1 KO"));
        let me = format_cast_log_panel(&entries, CastLogFilter::Me, 10);
        assert_eq!(me.lines().count(), 1);
        assert!(me.contains("Ignis"));
    }

    #[test]
    fn replay_transport_controls_speed_pause_scrub_and_clean_exit() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        let facts = ReplayFacts {
            map_title: "Gallows Bridges".into(),
            current_tick: 120,
            total_ticks: 1_200,
            current_turn: 2,
            current_round: 1,
            paused: false,
            speed: ReplaySpeed::Normal,
            finished: false,
            hash_verified: true,
            hash_mismatch: None,
            incompatible_reason: None,
            archive_summary: String::new(),
            winner: None,
            why: None,
            seeking: None,
            indexed_ticks: 0,
            local_only: false,
            indirect_damage: 0,
            knockout_without_line: false,
            builds: "Codex 1".into(),
            moment_ticks: vec![600],
            cast_log: vec![sample_entry(60, 0, false, 0, 1)],
        };
        let _ = m.update(UiAction::ReplayFacts(Box::new(facts)));
        assert_eq!(m.screen(), Screen::Replay);

        // Pause -> Play toggle.
        let eff = m.update(UiAction::Click(ids::BTN_REPLAY_PLAY_PAUSE.id()));
        assert_eq!(eff, vec![UiEffect::Replay(ReplayOp::SetPaused(true))]);
        assert_eq!(
            m.view().nodes[&ids::BTN_REPLAY_PLAY_PAUSE.id()].label,
            "Play"
        );
        let eff = m.update(UiAction::Click(ids::BTN_REPLAY_PLAY_PAUSE.id()));
        assert_eq!(eff, vec![UiEffect::Replay(ReplayOp::SetPaused(false))]);

        // Cycle every available speed, including slow motion.
        for expected in [
            ReplaySpeed::Double,
            ReplaySpeed::Quad,
            ReplaySpeed::Quarter,
            ReplaySpeed::Half,
            ReplaySpeed::Normal,
        ] {
            let eff = m.update(UiAction::Click(ids::BTN_REPLAY_SPEED.id()));
            assert_eq!(eff, vec![UiEffect::Replay(ReplayOp::SetSpeed(expected))]);
            assert_eq!(
                m.view().nodes[&ids::BTN_REPLAY_SPEED.id()].value.as_deref(),
                Some(expected.label())
            );
        }

        // Scrub timeline slider to 50% -> tick 600.
        let eff = m.update(UiAction::Select {
            id: ids::SLIDER_REPLAY_TIMELINE.id(),
            option: "50%".into(),
        });
        assert_eq!(eff, vec![UiEffect::Replay(ReplayOp::SeekTick(600))]);

        // Step Turn backward / forward and Restart.
        assert_eq!(
            m.update(UiAction::Click(ids::BTN_REPLAY_PREV_TURN.id())),
            vec![UiEffect::Replay(ReplayOp::StepTurn(-1))]
        );
        assert_eq!(
            m.update(UiAction::Click(ids::BTN_REPLAY_NEXT_TURN.id())),
            vec![UiEffect::Replay(ReplayOp::StepTurn(1))]
        );
        assert_eq!(
            m.update(UiAction::Click(ids::BTN_REPLAY_RESTART.id())),
            vec![UiEffect::Replay(ReplayOp::Restart)]
        );

        // By default the log leaves the opponent visible.
        assert!(
            !m.view()
                .nodes
                .contains_key(&ids::PANEL_REPLAY_CAST_LOG.id())
        );
        assert!(!m.view().nodes.contains_key(&ids::BTN_PARTY_OPEN.id()));
        let _ = m.update(UiAction::Click(ids::BTN_REPLAY_TOGGLE_LOG.id()));
        let _ = m.update(UiAction::Click(ids::BTN_REPLAY_LOG_FILTER.id()));
        assert_eq!(
            m.view().nodes[&ids::BTN_REPLAY_LOG_FILTER.id()]
                .value
                .as_deref(),
            Some("Highlights")
        );
        let _ = m.update(UiAction::Click(ids::BTN_REPLAY_TOGGLE_LOG.id()));
        assert!(
            !m.view()
                .nodes
                .contains_key(&ids::PANEL_REPLAY_CAST_LOG.id())
        );
        let _ = m.update(UiAction::Click(ids::BTN_REPLAY_TOGGLE_LOG.id()));
        assert!(
            m.view()
                .nodes
                .contains_key(&ids::PANEL_REPLAY_CAST_LOG.id())
        );

        // Exit Replay leaves zero leaks on Title.
        let eff = m.update(UiAction::Click(ids::BTN_REPLAY_EXIT.id()));
        assert!(eff.contains(&UiEffect::Replay(ReplayOp::Exit)));
        assert_eq!(m.screen(), Screen::Title);
        assert!(m.leaks().is_empty(), "leaks: {:?}", m.leaks());
    }

    #[test]
    fn title_import_rejects_bad_replay_code_and_surfaces_error() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_REPLAY_IMPORT.id()));
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_IMPORT_CODE.id()]);
        sh.act(UiAction::Type {
            id: ids::INPUT_IMPORT_CODE.id(),
            text: "not-a-replay".into(),
        });
        sh.act(UiAction::Click(ids::BTN_IMPORT_CONFIRM.id()));
        assert_eq!(
            sh.model.last_rejection(),
            Some(&ids::ERR_IMPORT_INVALID_REPLAY.id())
        );
        assert!(
            sh.snapshot()
                .nodes
                .contains_key(&ids::ERR_IMPORT_INVALID_REPLAY.id())
        );
    }

    #[test]
    fn a_too_long_replay_opens_the_share_window_to_explain_only() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::ReplayTooLongToShare);
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_SHARE_CODE.id()]);
        let nodes = sh.snapshot().nodes;
        assert!(
            nodes.contains_key(&ids::READOUT_SHARE_CODE.id()),
            "explanation shown"
        );
        assert!(
            nodes.contains_key(&ids::BTN_SHARE_CLOSE.id()),
            "Close shown"
        );
        assert!(
            !nodes.contains_key(&ids::BTN_SHARE_COPY.id()),
            "no Copy for a replay that can't be shared"
        );
        assert!(
            !nodes.contains_key(&ids::BTN_SHARE_REPLAY_FILE.id()),
            "no Save for a replay that can't be shared"
        );
        // A normal export then offers Copy and Save again.
        sh.act(UiAction::Click(ids::BTN_SHARE_CLOSE.id()));
        sh.act(UiAction::ReplayExported("arrp1.AAAA".into()));
        let nodes = sh.snapshot().nodes;
        assert!(
            nodes.contains_key(&ids::BTN_SHARE_COPY.id()),
            "Copy shown for a normal replay"
        );
        assert!(
            nodes.contains_key(&ids::BTN_SHARE_REPLAY_FILE.id()),
            "Save shown for a normal replay"
        );
    }
}

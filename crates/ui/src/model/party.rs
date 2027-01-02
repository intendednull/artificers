//! Global persistent Party UI state, banner, panel modal, invite parsing, and 3-2-1 match-launch
//! auto-follow (`Party-2`, `docs/handoff/hub-spec.md` §4).
//!
//! Pure Bevy-free model code: no sockets, no clocks, no browser APIs. Credentials (`MemberToken`,
//! `PartySecret`) live in `crates/client/src/party.rs` and are NEVER exposed in `UiSnapshot`.

use proto::party::PARTY_MAX_NAME_CHARS;
use proto::{
    MAX_PARTY_MEMBERS, MemberId, PARTY_CODE_LEN, PartyCode, PartyErrorCode, PartyState, Presence,
    RoomCode, normalize_activity_room_code, normalize_party_code, valid_party_name,
};

use super::lobby::RoomKind;
use super::status::Status;
use super::{Modal, NodeExt, Pending, Screen, UiModel, View, on_off};
use crate::ids::{self, QaId};
use crate::{LayoutMode, PartyConnStatus, PartyOp, PartyUiEvent, Role, UiEffect, UiNode};

/// What `btn.party.play` does.
enum PartyPlay {
    /// Go to the room a friend opened.
    Join(RoomCode),
    /// Open one, and the party follows.
    Open,
}

/// Countdown length (ms) for the 3-2-1 party match-launch auto-follow banner.
pub const FOLLOW_COUNTDOWN_MS: u32 = 3_000;

/// How long the server may show an old presence before we send ours again (ms).
const PRESENCE_RETRY_MS: u32 = 2_000;

/// Active match-launch follow prompt when a party member announces a game room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowPrompt {
    pub room: RoomCode,
    pub leader_name: String,
    pub remaining_ms: u32,
    /// `true` while 3-2-1 auto-follow is armed; `false` after clicking `Sit Out`, so subsequent
    /// announcements prompt only (`Join Now` / `Sit Out`) and never auto-join until the player
    /// manually clicks `Join Now` or leaves/rejoins the party.
    pub auto_join: bool,
}

/// Only a local request to host a new relay game can publish a room.
/// Keep the recipient and the slot we saw at the time of the request.
#[derive(Clone, Debug)]
struct GameLaunch {
    party: PartyCode,
    member: MemberId,
    stage: LaunchStage,
}

#[derive(Clone, Debug)]
enum LaunchStage {
    Creating {
        replacing: Option<RoomCode>,
        from_dialog: bool,
    },
    Announced(RoomCode),
}

/// Pure UI state for the global persistent party layer.
#[derive(Clone, Debug, Default)]
pub struct PartyUiState {
    pub(super) watching: Option<RoomCode>,
    pub conn: PartyConnStatus,
    pub me: Option<MemberId>,
    pub state: Option<PartyState>,
    pub name_input: String,
    /// Visible join input (never stores a `PartySecret` — any stray `secret=` is discarded on parse).
    pub code_input: String,
    pub follow: Option<FollowPrompt>,
    /// Room code the user explicitly clicked "Sit Out" on (prevents re-prompting for the same room).
    dismissed_game: Option<RoomCode>,
    // The party can still advertise a split trial when it connects after a reload.
    ended_trial: Option<RoomCode>,
    /// Set when the player clicks `Sit Out`: disables auto-join for all subsequent party launches
    /// until the player manually clicks `Join Now` or leaves/rejoins the party.
    follow_opted_out: bool,
    last_sent_presence: Option<Presence>,
    /// How long the server has shown us somewhere else than we are.
    presence_wrong_ms: u32,
    launch: Option<GameLaunch>,
    /// The room we are in, once the party itself has named it as its game. Only then may the
    /// room that follows it be announced: a room entered by an outside code stays private.
    pub(super) shared_room: Option<RoomCode>,
    /// `New Room` was pressed after a party match, and the new room is not settled yet.
    regroup: bool,
    watch_grace_ms: u32,
    watch_down: Option<RoomCode>,
    closed_ms: u32,
}

impl PartyUiState {
    /// Forgets everything about rooms that belonged to the party just left.
    fn forget_rooms(&mut self) {
        self.follow = None;
        self.launch = None;
        self.dismissed_game = None;
        self.ended_trial = None;
        self.follow_opted_out = false;
        self.shared_room = None;
        self.regroup = false;
        self.reset_watch_offer();
    }

    fn reset_watch_offer(&mut self) {
        self.watch_grace_ms = 0;
        self.watch_down = None;
        self.closed_ms = 0;
    }

    pub(super) fn trial_ended(&mut self, room: RoomCode) {
        if self.follow.as_ref().is_some_and(|f| f.room == room) {
            self.follow = None;
        }
        self.ended_trial = Some(room);
    }

    /// The party's current game room, if its code is well formed.
    fn game(&self) -> Option<RoomCode> {
        let raw = self.state.as_ref()?.game.as_ref()?;
        normalize_activity_room_code(&raw.0).filter(|game| self.ended_trial.as_ref() != Some(game))
    }

    /// The slot a launch meant to take is still as it was, or has been cleared since (the match
    /// before it ended meanwhile). Another room in it is somebody else's launch.
    fn slot_open(&self, replacing: &Option<RoomCode>) -> bool {
        let game = self.state.as_ref().and_then(|p| p.game.as_ref());
        game.is_none() || game == replacing.as_ref()
    }

    /// The party's match has begun: somebody plays and nobody waits in a room any more.
    fn game_running(&self) -> bool {
        let watched =
            self.state.as_ref().is_some_and(|p| p.watchable) && self.any_friend(Presence::Watching);
        (self.any_friend(Presence::InMatch) || watched)
            && !self.any_friend(Presence::AtStation(Presence::STATION_SIMULATOR))
    }

    fn any_friend(&self, want: Presence) -> bool {
        self.state.as_ref().is_some_and(|p| {
            p.members
                .iter()
                .any(|m| Some(m.id) != self.me && m.online && m.presence == want)
        })
    }

    /// Who to name for the party's room: a member waiting in it, else the leader.
    fn host_name(&self) -> String {
        let name = self.state.as_ref().and_then(|p| {
            let waiting = |m: &&proto::PartyMember| {
                Some(m.id) != self.me
                    && m.online
                    && m.presence == Presence::AtStation(Presence::STATION_SIMULATOR)
            };
            let leader = p.members.iter().find(|m| m.id == p.leader);
            leader
                .filter(waiting)
                .or_else(|| p.members.iter().find(waiting))
                .or(leader)
                .map(|m| m.name.clone())
        });
        name.unwrap_or_else(|| "Party".to_owned())
    }

    pub fn is_leader(&self) -> bool {
        matches!((self.me, &self.state), (Some(me), Some(s)) if s.leader == me)
    }

    pub fn can_launch(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| self.is_leader() || s.members_can_launch)
    }

    fn same_membership(&self, launch: &GameLaunch) -> bool {
        self.me == Some(launch.member)
            && self.state.as_ref().is_some_and(|p| p.code == launch.party)
    }
}

/// Maps the active screen to a client-settable `proto::Presence`.
pub fn screen_presence(screen: Screen) -> Presence {
    match screen {
        Screen::Title | Screen::Replay => Presence::InLab,
        Screen::LobbyRoom => Presence::AtStation(Presence::STATION_SIMULATOR),
        Screen::Spellcraft => Presence::AtStation(Presence::STATION_CRAFTING),
        Screen::PixelWardrobe => Presence::AtStation(Presence::STATION_CUSTOMIZE),
        Screen::WorldCanvas => Presence::AtStation(Presence::STATION_WORLDS),
        Screen::Match { sandbox: true } => Presence::InPractice,
        Screen::Match { sandbox: false } => Presence::InMatch,
    }
}

/// Parses a typed party code or pasted invite URL (`#p=<code>`, `?party=<code>`, etc.).
///
/// Invite links never carry or grant `PartySecret` (`hub-spec.md` §4.3); any stray `secret=`
/// parameter is stripped and discarded so secrets never appear in `UiSnapshot` or visible inputs.
pub fn parse_party_invite_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut code_part: Option<&str> = None;

    // Scan both query (`?…`) and fragment (`#…`) segments if present.
    let has_url_delim = trimmed.contains('?') || trimmed.contains('#') || trimmed.contains('=');
    if has_url_delim {
        let mut segments = Vec::new();
        if let Some((_, after_q)) = trimmed.split_once('?') {
            let (q, h) = after_q
                .split_once('#')
                .map_or((after_q, None), |(q, h)| (q, Some(h)));
            segments.push(q);
            if let Some(h) = h {
                segments.push(h);
            }
        } else if let Some((_, after_h)) = trimmed.split_once('#') {
            segments.push(after_h);
        } else {
            segments.push(trimmed);
        }
        for seg in segments {
            for kv in seg.split('&') {
                if let Some((k, v)) = kv.split_once('=') {
                    let v = v.split_whitespace().next().unwrap_or("");
                    if matches!(k.trim(), "party" | "p") && !v.is_empty() && code_part.is_none() {
                        code_part = Some(v);
                    }
                }
            }
        }
    }

    let visible_raw = code_part.unwrap_or(trimmed);
    visible_raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(PARTY_CODE_LEN + 4)
        .collect::<String>()
        .to_ascii_uppercase()
}

fn party_error_message(code: PartyErrorCode) -> &'static str {
    match code {
        PartyErrorCode::PartyNotFound => "Party not found or expired",
        PartyErrorCode::PartyFull => "That party is full (8/8 members)",
        PartyErrorCode::PartyClosed => "That party is closed to new invites",
        PartyErrorCode::NotLeader => "Only the party leader can do that",
        PartyErrorCode::BadToken => "Party session expired — rejoin by code",
        PartyErrorCode::BadRevivalProof => "Invalid party invite credentials",
        PartyErrorCode::VersionMismatch => super::OUTDATED,
        PartyErrorCode::RateLimited => "Too many party requests — wait a moment",
        PartyErrorCode::TooLarge | PartyErrorCode::Malformed => "Invalid party request",
        PartyErrorCode::CannotWatch => "You can’t watch this match",
        PartyErrorCode::CannotKickSelf => "You cannot kick yourself — use Leave Party",
    }
}

fn format_members_summary(p: &PartyState, me: Option<MemberId>) -> String {
    p.members
        .iter()
        .map(|m| {
            let crown = if m.id == p.leader { "[Leader] " } else { "" };
            let you = if Some(m.id) == me { " (You)" } else { "" };
            format!("{crown}{}{you} [{}]", m.name, Status::of(m).word())
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The same in full sentences, for whoever has the list read out.
fn format_members_sentences(p: &PartyState, me: Option<MemberId>) -> String {
    (p.members.iter().filter(|m| Some(m.id) != me))
        .map(|m| Status::of(m).sentence(&m.name))
        .collect::<Vec<_>>()
        .join(". ")
}

fn party_status_text(conn: PartyConnStatus, p: &PartyState) -> String {
    let label = match conn {
        PartyConnStatus::Connected => "Connected",
        PartyConnStatus::Reconnecting => "Reconnecting…",
        PartyConnStatus::IdleHidden => "Away (Idle)",
        PartyConnStatus::Connecting => "Connecting…",
        PartyConnStatus::Creating => "Creating…",
        PartyConnStatus::Disconnected => "Offline",
    };
    format!("{label} · {}/{MAX_PARTY_MEMBERS}", p.members.len())
}

impl UiModel {
    /// Current party snapshot, if joined.
    pub fn party(&self) -> Option<&PartyState> {
        self.party.state.as_ref()
    }

    /// Our `MemberId` inside the current party, if welcomed.
    pub fn party_member_id(&self) -> Option<MemberId> {
        self.party.me
    }

    /// Connection lifecycle of the party socket.
    pub fn party_conn(&self) -> PartyConnStatus {
        self.party.conn
    }

    /// Remaining ms on an active 3-2-1 match-launch follow prompt (when auto-join is armed).
    pub fn party_follow_remaining_ms(&self) -> Option<u32> {
        self.party
            .follow
            .as_ref()
            .filter(|f| f.auto_join)
            .map(|f| f.remaining_ms)
    }

    /// `true` when clicking Quick Duel should open a Relay Duel room so party members can follow
    /// together (active party with >= 2 members and launch permission).
    pub(super) fn party_should_launch_relay(&self) -> bool {
        !self.rooms_refused
            && self.party.conn == PartyConnStatus::Connected
            && self.party.can_launch()
            && self
                .party
                .state
                .as_ref()
                .is_some_and(|p| p.members.len() >= 2)
    }

    /// Open `modal.party`, seeding the display-name input from the profile name if empty.
    pub(super) fn open_party_modal(&mut self) {
        if self.party.name_input.is_empty() {
            self.party.name_input = self.profile_name.clone();
        }
        self.clear_errs("err.party.");
        self.open(Modal::Party);
    }

    pub(super) fn party_type(&mut self, id: &QaId, text: String) {
        match id.as_str() {
            "input.party.name" => {
                self.party.name_input = text.chars().take(PARTY_MAX_NAME_CHARS).collect();
                self.errs.remove(&ids::ERR_PARTY_EMPTY_NAME.id());
                self.errs.remove(&ids::ERR_PARTY_FAILED.id());
            }
            "input.party.code" => {
                self.party.code_input = parse_party_invite_input(&text);
                self.errs.remove(&ids::ERR_PARTY_INVALID_CODE.id());
                self.errs.remove(&ids::ERR_PARTY_FAILED.id());
            }
            _ => {}
        }
    }

    pub(super) fn party_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.party.open" => {
                self.open_party_modal();
                Vec::new()
            }
            "btn.party.close" => {
                self.close(Modal::Party);
                self.clear_errs("err.party.");
                Vec::new()
            }
            "btn.party.create" => {
                let name = self.party.name_input.trim().to_owned();
                if !valid_party_name(&name) {
                    self.reject(
                        ids::ERR_PARTY_EMPTY_NAME,
                        "Enter a valid display name (1–16 characters)",
                    );
                    return Vec::new();
                }
                let saved = self.keep_name(&name);
                self.clear_errs("err.party.");
                self.party.conn = PartyConnStatus::Creating;
                self.set_pending(Pending::PartyCreate);
                let mut out = vec![UiEffect::Party(PartyOp::Create { name })];
                out.extend(saved);
                out
            }
            "btn.party.paste_code" => self.paste_effect(ids::INPUT_PARTY_CODE),
            "btn.party.join" => {
                let name = self.party.name_input.trim().to_owned();
                let code = normalize_party_code(&self.party.code_input);
                if !valid_party_name(&name) {
                    self.reject(
                        ids::ERR_PARTY_EMPTY_NAME,
                        "Enter a valid display name (1–16 characters)",
                    );
                }
                if code.is_none() {
                    self.reject(
                        ids::ERR_PARTY_INVALID_CODE,
                        "Party codes are 13 Crockford letters or digits",
                    );
                }
                match code {
                    Some(code) if valid_party_name(&name) => {
                        let saved = self.keep_name(&name);
                        self.party.code_input = code.0.clone();
                        self.clear_errs("err.party.");
                        self.party.conn = PartyConnStatus::Connecting;
                        self.set_pending(Pending::PartyJoin);
                        let mut out = vec![UiEffect::Party(PartyOp::Join {
                            code,
                            name,
                            secret: None,
                        })];
                        out.extend(saved);
                        out
                    }
                    _ => Vec::new(),
                }
            }
            "btn.party.copy_link" => {
                let Some(code) = self.party.state.as_ref().map(|p| p.code.0.clone()) else {
                    return Vec::new();
                };
                // Outgoing invite links carry `#p=<code>` (hub-spec §4.3); never include PartySecret
                // so a closed party cannot be bypassed and no secret hits HTTP logs/history.
                // The browser shell expands `#p=<code>` to `{origin}/#p=<code>`.
                self.copy_effect(
                    ids::TOAST_PARTY_COPIED,
                    "Party invite link copied",
                    format!("#p={code}"),
                )
            }
            "btn.party.play" => match self.party_play() {
                Some(PartyPlay::Join(room)) => {
                    self.party.follow_opted_out = false;
                    self.join_party_room(room)
                }
                Some(PartyPlay::Open) => {
                    self.modals.clear();
                    self.suggest_create_mode();
                    self.lobby.create_name = self.profile_name.clone();
                    self.lobby.retry = None;
                    self.submit_create(crate::RoomTransport::Relay)
                }
                None => Vec::new(),
            },
            "btn.party.leave" => {
                self.party.conn = PartyConnStatus::Disconnected;
                self.party.me = None;
                self.party.state = None;
                self.party.forget_rooms();
                self.party.last_sent_presence = None;
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                }
                self.clear_errs("err.party.");
                let mut out = if self.party.watching.is_some() {
                    self.go_title()
                } else {
                    Vec::new()
                };
                out.push(UiEffect::Party(PartyOp::Leave));
                out
            }
            "toggle.party.open" => {
                let Some(open) = self.party.state.as_ref().map(|p| !p.open) else {
                    return Vec::new();
                };
                vec![UiEffect::Party(PartyOp::SetOpen(open))]
            }
            "toggle.party.members_launch" => {
                let Some(allow) = self.party.state.as_ref().map(|p| !p.members_can_launch) else {
                    return Vec::new();
                };
                vec![UiEffect::Party(PartyOp::SetMembersCanLaunch(allow))]
            }
            "btn.party.watch" => self.watch_party_game(),
            "btn.party.join_practice" if self.practice_friend().is_some() => {
                self.modals.clear();
                self.start_sandbox()
            }
            "btn.party.follow_now" => {
                self.party.follow_opted_out = false;
                self.accept_party_follow()
            }
            "btn.party.follow_cancel" => {
                self.party.follow_opted_out = true;
                if let Some(f) = self.party.follow.take() {
                    self.party.dismissed_game = Some(f.room);
                }
                Vec::new()
            }
            s if s.starts_with("btn.party.promote.") => {
                let Some(idx) = s
                    .strip_prefix("btn.party.promote.")
                    .and_then(|n| n.parse::<usize>().ok())
                else {
                    return Vec::new();
                };
                let Some(target) = self
                    .party
                    .state
                    .as_ref()
                    .and_then(|p| p.members.get(idx))
                    .map(|m| m.id)
                else {
                    return Vec::new();
                };
                vec![UiEffect::Party(PartyOp::TransferLeader(target))]
            }
            s if s.starts_with("btn.party.kick.") => {
                let Some(idx) = s
                    .strip_prefix("btn.party.kick.")
                    .and_then(|n| n.parse::<usize>().ok())
                else {
                    return Vec::new();
                };
                let Some(target) = self
                    .party
                    .state
                    .as_ref()
                    .and_then(|p| p.members.get(idx))
                    .map(|m| m.id)
                else {
                    return Vec::new();
                };
                vec![UiEffect::Party(PartyOp::Kick(target))]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn party_tick(&mut self, dt_ms: u32) -> Vec<UiEffect> {
        let was_late = self.too_late_to_watch();
        let near_end = self.almost_over();
        self.party.watch_grace_ms = self.party.watch_grace_ms.saturating_sub(dt_ms);
        if self
            .party
            .state
            .as_ref()
            .is_some_and(|p| p.live_watch == Some(proto::LiveWatch::Closed))
        {
            self.party.closed_ms = self.party.closed_ms.saturating_add(dt_ms);
        }
        if was_late != self.too_late_to_watch() || near_end != self.almost_over() {
            self.bump_view();
        }
        // Keep the invitation until the viewer returns. A hidden countdown
        // must never pull the player out of a recording.
        if self.screen == Screen::Replay || self.party.conn != PartyConnStatus::Connected {
            return Vec::new();
        }
        let mut out = self.party_presence_retry(dt_ms);
        if self.party.regroup {
            out.extend(self.party_regroup());
            return out;
        }
        out.extend(self.party_follow_tick(dt_ms));
        out
    }

    /// The server drops a presence that follows others too quickly. Friends decide by it whether
    /// a match runs, so say it again until it is right.
    fn party_presence_retry(&mut self, dt_ms: u32) -> Vec<UiEffect> {
        let want = self.my_presence();
        let wrong = self.party.state.as_ref().is_some_and(|p| {
            p.members
                .iter()
                .any(|m| Some(m.id) == self.party.me && m.presence != want)
        });
        if !wrong {
            self.party.presence_wrong_ms = 0;
            return Vec::new();
        }
        self.party.presence_wrong_ms = self.party.presence_wrong_ms.saturating_add(dt_ms);
        if self.party.presence_wrong_ms < PRESENCE_RETRY_MS {
            return Vec::new();
        }
        self.party.presence_wrong_ms = 0;
        self.party.last_sent_presence = None;
        self.party_on_screen_changed()
    }

    fn party_follow_tick(&mut self, dt_ms: u32) -> Vec<UiEffect> {
        if self.in_running_match() {
            self.party.follow = None;
            return Vec::new();
        }
        // Never count down behind an editor, another room or an obscuring
        // modal. The party's own window shows the countdown itself.
        // In Practice a deliberate Join Now is still available.
        if self.feedback_active
            || self.screen != Screen::Title
            || !(self.modals.is_empty() || self.in_party_window())
            || self.pending().is_some()
            || self.party.game_running()
            || self.can_watch()
        {
            return Vec::new();
        }
        let should_join = if let Some(f) = &mut self.party.follow
            && f.auto_join
        {
            f.remaining_ms = f.remaining_ms.saturating_sub(dt_ms);
            f.remaining_ms == 0
        } else {
            false
        };
        if should_join {
            self.accept_party_follow()
        } else {
            Vec::new()
        }
    }

    /// The party window is what the player sees, over nothing but the Lab's own panels.
    fn in_party_window(&self) -> bool {
        self.modals.split_last().is_some_and(|(top, below)| {
            *top == Modal::Party
                && (below.iter()).all(|m| matches!(m, Modal::HubSimulator | Modal::HubMenu))
        })
    }

    /// Whom the player is about to follow, and in how many seconds, while that is counted down in
    /// the Lab.
    fn party_countdown(&self) -> Option<(&str, u32)> {
        let f = self.party.follow.as_ref().filter(|f| f.auto_join)?;
        (self.screen == Screen::Title
            && self.party.conn == PartyConnStatus::Connected
            && !self.party.game_running()
            && !self.can_watch())
        .then(|| (&*f.leader_name, f.remaining_ms.div_ceil(1000).clamp(1, 3)))
    }

    pub(super) fn party_counts_down(&self) -> bool {
        self.party_countdown().is_some()
    }

    pub fn watching_room(&self) -> Option<&str> {
        if self.watching() && self.in_running_match() {
            self.room.as_ref().map(|r| r.lobby.room.0.as_str())
        } else {
            None
        }
    }
    /// The match that this page looks at without a seat of its own, from the press on Watch on. Not for a player
    /// who is out, was taken out of the match or gave up and looks on ([`Self::watching_room`] counts them):
    /// after a reload they go back to their seat.
    pub fn room_watched_without_seat(&self) -> Option<&str> {
        let seated = self.room.as_ref().is_some_and(|r| r.seat.is_some());
        let room = self.party.watching.as_ref().filter(|_| !seated)?;
        Some(room.0.as_str())
    }
    // Closed is the first evidence that at least 100 s have elapsed.
    // After another 75 s the start of the 180 s ring is nearly gone.
    pub(super) fn almost_over(&self) -> bool {
        self.party.closed_ms >= 75_000
    }

    pub fn begin_watch_press(&mut self) -> Option<RoomCode> {
        if !self.can_watch() {
            return None;
        }
        self.party.watch_down = self.party.game();
        self.party.watch_down.clone()
    }
    pub fn watch_press_current(&self, room: &RoomCode) -> bool {
        self.party.watch_down.as_ref() == Some(room)
            && self.party.game().as_ref() == Some(room)
            && self.can_watch()
    }
    pub fn end_watch_press(&mut self) {
        if self.party.watch_down.take().is_some() {
            self.bump_view();
        }
    }
    pub(super) fn too_late_to_watch(&self) -> bool {
        self.window_closed() && self.party.watch_grace_ms == 0 && self.party.watch_down.is_none()
    }
    fn window_closed(&self) -> bool {
        match self.party.state.as_ref().and_then(|p| p.live_watch) {
            Some(proto::LiveWatch::Closed) => true,
            Some(proto::LiveWatch::Desktop) => self.layout == crate::LayoutMode::CompactTouch,
            _ => false,
        }
    }
    fn closed_watch_text(&self) -> String {
        if self.almost_over() {
            return "Almost over · you join the next one".into();
        }
        let name = self
            .party
            .state
            .as_ref()
            .and_then(|p| {
                p.members
                    .iter()
                    .find(|m| m.online && m.presence == Presence::InMatch)
            })
            .map_or("A friend", |m| m.name.as_str());
        format!("{} · You join the next one", Status::Match.sentence(name))
    }
    pub(super) fn can_watch(&self) -> bool {
        !self.rooms_refused
            && !self.too_late_to_watch() && self.party.conn == PartyConnStatus::Connected
            && self.party.state.as_ref().is_some_and(|p| p.watchable)
            && self.party.game().is_some()
            // Messages cross at the start and the end of a match. Then the room is there to join.
            && self.party.game_running()
            && self.party.watching.is_none()
            && self.pending().is_none()
            && matches!(self.screen, Screen::Title | Screen::Match { sandbox: true })
    }
    pub(super) fn watch_party_game(&mut self) -> Vec<UiEffect> {
        if !self.can_watch() {
            return Vec::new();
        }
        let Some(code) = self.party.game() else {
            return Vec::new();
        };
        let mut out = self.go_title();
        self.party.follow = None;
        self.party.watching = Some(code.clone());
        self.set_pending(Pending::Join);
        self.toast(ids::TOAST_PARTY_NOTICE, "Joining…");
        out.push(UiEffect::WatchRoom {
            code,
            name: self.profile_name.clone(),
        });
        out
    }
    fn my_presence(&self) -> Presence {
        if self.watching_room().is_some() {
            return Presence::Watching;
        }
        match self.screen {
            Screen::Match { sandbox: false } if !self.in_running_match() => {
                Presence::ReadingSummary
            }
            screen => screen_presence(screen),
        }
    }

    /// A real match that is still being played here, not its summary.
    fn in_running_match(&self) -> bool {
        matches!(self.screen, Screen::Match { sandbox: false }) && self.hud.post_facts().is_none()
    }

    /// Two friends pressed `New Room` at once: the party takes one room, and whoever sits alone
    /// in the other joins it.
    fn party_regroup(&mut self) -> Vec<UiEffect> {
        if self.pending().is_some() {
            return Vec::new();
        }
        let Some(room) = self
            .room
            .as_ref()
            .filter(|_| self.screen == Screen::LobbyRoom)
        else {
            self.party.regroup = false;
            return Vec::new();
        };
        let people = room
            .lobby
            .seats
            .iter()
            .filter(|s| s.kind == proto::SeatKind::Human)
            .count();
        let Some(game) = self.party.game() else {
            return Vec::new();
        };
        self.party.regroup = false;
        if people > 1 || room.lobby.room == game || self.party.game_running() {
            return Vec::new();
        }
        self.join_party_room(game)
    }

    /// Joins the party's room `game`, also after sitting it out.
    fn join_party_room(&mut self, game: RoomCode) -> Vec<UiEffect> {
        self.party.dismissed_game = None;
        self.party.follow = Some(FollowPrompt {
            room: game,
            leader_name: self.party.host_name(),
            remaining_ms: 0,
            auto_join: false,
        });
        self.accept_party_follow()
    }

    /// What the party panel's button does here. Only in the Lab or Practice: at a workbench it
    /// would throw a draft away.
    fn party_play(&self) -> Option<PartyPlay> {
        let free = matches!(self.screen, Screen::Title | Screen::Match { sandbox: true })
            && self.room.is_none()
            && self.party.conn == PartyConnStatus::Connected;
        if !free || self.party.game_running() || self.rooms_refused {
            return None;
        }
        let p = self.party.state.as_ref()?;
        if let Some(game) = self.party.game() {
            return Some(PartyPlay::Join(game));
        }
        let friends = p.members.iter().filter(|m| m.online).count() >= 2;
        (friends && self.party.can_launch()).then_some(PartyPlay::Open)
    }

    /// The first friend in Practice, while `Practice` in the Lab leads to them. The party has one
    /// Practice, so one entry with a button is enough.
    pub fn practice_friend(&self) -> Option<MemberId> {
        if self.screen != Screen::Title
            || self.pending().is_some()
            || self.party.conn != PartyConnStatus::Connected
            || self.rooms_refused
        {
            return None;
        }
        let p = self.party.state.as_ref()?;
        let mut there = (p.members.iter())
            .filter(|m| Some(m.id) != self.party.me && Status::of(m) == Status::Practice);
        let first = there.next()?.id;
        // Whoever comes when all places are taken only watches.
        (there.count() + 1 < usize::from(proto::MAX_SEATS)).then_some(first)
    }

    /// `New Room` after a relay match in `finished`. Effects if the party already waits in its
    /// next room; otherwise the new room is announced once it exists, but only if `finished`
    /// was the party's own.
    pub(super) fn party_next_match(&mut self, finished: &RoomCode) -> Option<Vec<UiEffect>> {
        if self.party_next_room().is_some() {
            self.party.watching = None;
            return Some(self.accept_party_follow());
        }
        self.party.regroup = self.party.conn == PartyConnStatus::Connected
            && self.party.can_launch()
            && self.party.shared_room.as_ref() == Some(finished);
        None
    }

    /// The name of whoever opened the party's next room, while it can be joined.
    pub(super) fn party_next_room(&self) -> Option<&str> {
        let f = self.party.follow.as_ref()?;
        (self.party.conn == PartyConnStatus::Connected && !self.party.game_running())
            .then_some(f.leader_name.as_str())
    }

    /// The match in our room has a result. The party's game is over, so nobody is sent to it.
    pub(super) fn party_on_match_over(&mut self) -> Vec<UiEffect> {
        let Some(room) = self.room.as_ref().map(|r| r.lobby.room.clone()) else {
            return Vec::new();
        };
        self.party_clear_game(&room)
    }

    fn party_clear_game(&self, room: &RoomCode) -> Vec<UiEffect> {
        if self.party.watching.is_none()
            && self.party.conn == PartyConnStatus::Connected
            && self.party.can_launch()
            && self.party.shared_room.as_ref() == Some(room)
            && self.party.game().as_ref() == Some(room)
        {
            vec![UiEffect::Party(PartyOp::ClearGame { room: room.clone() })]
        } else {
            Vec::new()
        }
    }

    fn accept_party_follow(&mut self) -> Vec<UiEffect> {
        // Never pull the player out of a real live match, nor send them to one they cannot join.
        if self.in_running_match() {
            self.party.follow = None;
            return Vec::new();
        }
        if self.party.game_running() {
            return Vec::new();
        }
        let Some(f) = self.party.follow.take() else {
            return Vec::new();
        };
        // Defense in depth: validate & normalize room code before emitting JoinRoom.
        let Some(code) = normalize_activity_room_code(&f.room.0) else {
            return Vec::new();
        };
        let current = self
            .party
            .state
            .as_ref()
            .and_then(|p| p.game.as_ref())
            .and_then(|room| normalize_activity_room_code(&room.0));
        if self.party.conn != PartyConnStatus::Connected
            || current.as_ref() != Some(&code)
            || self.party.dismissed_game.as_ref() == Some(&code)
        {
            return Vec::new();
        }
        self.party.dismissed_game = Some(code.clone());
        // Already in the announced room: nothing to do.
        if self.room.as_ref().is_some_and(|r| r.lobby.room == code) {
            return Vec::new();
        }
        let mut out = Vec::new();
        // Leave any previous room/sandbox cleanly before joining the party's match room.
        if self.room.take().is_some() || self.hud.active {
            out.push(UiEffect::LeaveRoom);
            self.hud = super::HudState::default();
        }
        if matches!(self.screen, Screen::Match { .. } | Screen::LobbyRoom) {
            self.screen = Screen::Title;
        }
        self.modals.clear();
        self.clear_errs("err.");
        self.set_pending(Pending::Join);
        out.push(UiEffect::JoinRoom {
            code,
            name: self.profile_name.clone(),
        });
        out
    }

    pub(super) fn party_event(&mut self, ev: PartyUiEvent) -> Vec<UiEffect> {
        let before = self.party.game();
        let offered = self.can_watch() && !self.window_closed();
        let effects = self.apply_party_event(ev);
        if self.party.conn != PartyConnStatus::Connected
            || before != self.party.game()
            || !self.party.state.as_ref().is_some_and(|p| p.watchable)
            || !self.party.game_running()
        {
            self.party.reset_watch_offer();
        } else if offered && self.window_closed() {
            self.party.watch_grace_ms = 1_000;
        }
        effects
    }

    fn apply_party_event(&mut self, ev: PartyUiEvent) -> Vec<UiEffect> {
        match ev {
            PartyUiEvent::Welcome { member_id, state } => {
                // The window has done its work: the friends are in the Lab. Whoever made the party
                // still needs it, for the invite link.
                if self.pending() == Some(Pending::PartyJoin) {
                    if self.in_party_window() {
                        self.modals.clear();
                    } else {
                        self.close(Modal::Party);
                    }
                }
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                }
                if self
                    .party
                    .state
                    .as_ref()
                    .is_some_and(|p| p.code != state.code)
                {
                    self.party.shared_room = None;
                    self.party.regroup = false;
                }
                self.party.conn = PartyConnStatus::Connected;
                self.outdated = self.rooms_refused;
                self.party.me = Some(member_id);
                self.party.state = Some(*state);
                self.party.code_input.clear();
                self.clear_errs("err.party.");
                self.sync_follow_from_state();
                self.party.last_sent_presence = None;
                self.party_on_screen_changed()
            }
            PartyUiEvent::State(state) => {
                self.party.state = Some(*state);
                self.sync_follow_from_state();
                Vec::new()
            }
            PartyUiEvent::CodeRotated { code } => {
                self.party.follow = None;
                self.party.launch = None;
                if let Some(p) = &mut self.party.state {
                    p.lab = None;
                    p.practice = None;
                    p.code = code;
                }
                self.toast(ids::TOAST_PARTY_NOTICE, "Party code rotated for security");
                Vec::new()
            }
            PartyUiEvent::IdleDisconnected => {
                self.party.conn = PartyConnStatus::IdleHidden;
                Vec::new()
            }
            PartyUiEvent::Reconnecting => {
                self.party.conn = PartyConnStatus::Reconnecting;
                Vec::new()
            }
            PartyUiEvent::Reconnected => {
                self.party.conn = PartyConnStatus::Connected;
                self.party.last_sent_presence = None;
                self.party_on_screen_changed()
            }
            ended @ (PartyUiEvent::Kicked | PartyUiEvent::Left) => {
                if matches!(
                    self.pending(),
                    Some(Pending::PartyJoin | Pending::PartyCreate)
                ) {
                    self.pending = None;
                }
                self.party.conn = PartyConnStatus::Disconnected;
                self.party.me = None;
                self.party.state = None;
                self.party.forget_rooms();
                self.party.last_sent_presence = None;
                if matches!(ended, PartyUiEvent::Kicked) {
                    let why = "You were removed from the party";
                    if self.party.watching.is_some() {
                        self.landing_notice(why);
                    } else {
                        self.toast(ids::TOAST_PARTY_NOTICE, why);
                    }
                }
                if self.party.watching.is_some() {
                    self.go_title()
                } else {
                    Vec::new()
                }
            }
            PartyUiEvent::Error(PartyErrorCode::CannotWatch) if self.party.watching.is_some() => {
                self.join_failed(proto::ErrorCode::CannotWatch)
            }
            PartyUiEvent::Error(code) => {
                let msg = party_error_message(code);
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                    self.party.conn = PartyConnStatus::Disconnected;
                }
                self.outdated |= code == PartyErrorCode::VersionMismatch;
                if self.modals.contains(&Modal::Party) {
                    self.reject(ids::ERR_PARTY_FAILED, msg);
                } else if code != PartyErrorCode::VersionMismatch || self.screen != Screen::Title {
                    self.toast(ids::TOAST_PARTY_NOTICE, msg);
                }
                Vec::new()
            }
            PartyUiEvent::Failed(reason) => {
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                }
                self.party.conn = PartyConnStatus::Disconnected;
                self.party.me = None;
                self.party.state = None;
                self.party.forget_rooms();
                self.party.last_sent_presence = None;
                if self.modals.contains(&Modal::Party) {
                    self.reject(ids::ERR_PARTY_FAILED, reason);
                } else {
                    self.toast(ids::TOAST_PARTY_NOTICE, &reason);
                }
                Vec::new()
            }
        }
    }

    fn sync_follow_from_state(&mut self) {
        let Some(p) = self.party.state.as_ref().filter(|_| !self.rooms_refused) else {
            self.party.follow = None;
            return;
        };
        if p.game.is_none() {
            self.party.dismissed_game = None;
        }
        let Some(game) = self.party.game() else {
            self.party.follow = None;
            return;
        };
        // Already in this game room, already in a real match, or explicitly dismissed.
        if self.party.watching.as_ref() == Some(&game) {
            self.party.follow = None;
            return;
        }
        let in_same_room = self.room.as_ref().is_some_and(|r| r.lobby.room == game);
        if in_same_room {
            self.party.shared_room = Some(game.clone());
        }
        if in_same_room
            || self.in_running_match()
            || self.party.dismissed_game.as_ref() == Some(&game) && !p.watchable
        {
            self.party.follow = None;
            return;
        }
        let leader_name = self.party.host_name();
        if let Some(f) = &mut self.party.follow
            && f.room == game
        {
            f.leader_name = leader_name;
            return;
        }
        let auto_join = !self.party.follow_opted_out;
        // The banner is in the Lab. At a workbench, a short word says where to go.
        if matches!(
            self.screen,
            Screen::Spellcraft | Screen::PixelWardrobe | Screen::WorldCanvas
        ) && !self.party.game_running()
        {
            let text = format!("{leader_name} opened a room · Return to the Lab to join");
            self.toast(ids::TOAST_PARTY_NOTICE, &text);
        }
        self.party.follow = Some(FollowPrompt {
            room: game,
            leader_name,
            remaining_ms: if auto_join { FOLLOW_COUNTDOWN_MS } else { 0 },
            auto_join,
        });
    }

    /// Record intent when the UI emits the request. By the time RoomJoined
    /// arrives a party may have changed and the room may already have an admin.
    pub(super) fn party_track_launch(&mut self, effects: &[UiEffect]) {
        // Following another player, changing rooms and rematches of an outside
        // room (LeaveRoom + CreateRoom) are not requests to launch a party game.
        // After the party's own match, `New Room` is one (`regroup`).
        if effects.iter().any(|e| {
            matches!(e, UiEffect::JoinRoom { .. })
                || matches!(e, UiEffect::LeaveRoom) && !self.party.regroup
        }) {
            self.party.launch = None;
            return;
        }
        if let Some(UiEffect::CreateRoom { transport, .. }) = effects
            .iter()
            .find(|e| matches!(e, UiEffect::CreateRoom { .. }))
        {
            self.party.launch = None;
            if *transport == crate::RoomTransport::Relay
                && self.pending() == Some(Pending::Create)
                && self.party.conn == PartyConnStatus::Connected
                && self.party.can_launch()
                && let (Some(p), Some(member)) = (&self.party.state, self.party.me)
            {
                self.party.launch = Some(GameLaunch {
                    party: p.code.clone(),
                    member,
                    stage: LaunchStage::Creating {
                        replacing: p.game.clone(),
                        from_dialog: self.modals.contains(&Modal::LobbyCreate),
                    },
                });
            }
            return;
        }
        let Some(launch) = &self.party.launch else {
            return;
        };
        let current = self.party.same_membership(launch)
            && match &launch.stage {
                LaunchStage::Creating {
                    replacing,
                    from_dialog,
                } => {
                    self.pending() == Some(Pending::Create)
                        && self.party.conn == PartyConnStatus::Connected
                        && self.party.can_launch()
                        && self.party.slot_open(replacing)
                        && (!from_dialog || self.modals.contains(&Modal::LobbyCreate))
                }
                LaunchStage::Announced(code) => self
                    .room
                    .as_ref()
                    .is_some_and(|r| r.kind == RoomKind::Relay && r.lobby.room == *code),
            };
        if !current {
            self.party.launch = None;
        }
    }

    /// A guest, spectator or reconnect can receive exactly the same RoomJoined
    /// as a host. Never infer permission to share a code from that event alone.
    pub(super) fn party_on_room_joined(&mut self) -> Vec<UiEffect> {
        let Some(room) = &self.room else {
            return Vec::new();
        };
        let code = room.lobby.room.clone();
        if self.party.follow.as_ref().is_some_and(|f| f.room == code) {
            self.party.follow = None;
        }
        if self.party.watching.is_some() {
            let notice = ids::TOAST_PARTY_NOTICE.id();
            self.toasts
                .retain(|(id, text, _)| *id != notice || text != "Joining…");
            return Vec::new();
        }
        self.party.shared_room = self.party.game().filter(|g| *g == code);
        let Some(launch) = &self.party.launch else {
            return Vec::new();
        };
        let LaunchStage::Creating { replacing, .. } = &launch.stage else {
            return Vec::new();
        };
        if room.kind != RoomKind::Relay
            || !room.is_admin()
            || room.lobby.started
            || normalize_activity_room_code(&code.0).as_ref() != Some(&code)
            || self.party.conn != PartyConnStatus::Connected
            || !self.party.can_launch()
            || !self.party.same_membership(launch)
            || !self.party.slot_open(replacing)
            || replacing.as_ref() == Some(&code)
        {
            return Vec::new();
        }
        let replacing = self.party().and_then(|p| p.game.clone());
        if let Some(launch) = &mut self.party.launch {
            launch.stage = LaunchStage::Announced(code.clone());
        }
        vec![UiEffect::Party(PartyOp::AnnounceGame {
            room: code,
            replacing,
        })]
    }

    /// Called when leaving a room (`go_title`): leaves the party intact. The last person out of
    /// the party's room clears `party.game`; while others stay, the room is still the party's.
    /// We are not asked back into a room we just left.
    pub(super) fn party_on_room_left(&mut self, old: Option<super::RoomState>) -> Vec<UiEffect> {
        if self.party.watching.take().is_some() {
            self.party.shared_room = None;
            self.sync_follow_from_state();
            return Vec::new();
        }
        self.party.launch = None;
        self.party.regroup = false;
        let Some(room) = old.filter(|r| r.kind == RoomKind::Relay) else {
            self.party.shared_room = None;
            return Vec::new();
        };
        let code = room.lobby.room.clone();
        let me = room.my_seat().and_then(|s| s.owner);
        let others = room
            .lobby
            .seats
            .iter()
            .any(|s| s.kind == proto::SeatKind::Human && s.owner.is_some() && s.owner != me);
        let out = if others {
            Vec::new()
        } else {
            self.party_clear_game(&code)
        };
        self.party.shared_room = None;
        if self.party.game().as_ref() == Some(&code) {
            self.party.dismissed_game = Some(code);
            self.party.follow = None;
        }
        out
    }

    /// Syncs our screen presence to the party socket when connected and changed.
    pub(super) fn party_on_screen_changed(&mut self) -> Vec<UiEffect> {
        if self.in_running_match() {
            self.party.follow = None;
        }
        if self.party.conn != PartyConnStatus::Connected || self.party.state.is_none() {
            return Vec::new();
        }
        let want = self.my_presence();
        if self.party.last_sent_presence == Some(want) {
            return Vec::new();
        }
        self.party.last_sent_presence = Some(want);
        vec![UiEffect::Party(PartyOp::SetPresence(want))]
    }

    // -----------------------------------------------------------------------------------------
    // View builders

    /// The Lab opens this through the Simulator. Editors keep their party control.
    pub(super) fn party_pill(&self, v: &mut View) {
        match &self.party.state {
            None => {
                v.put(
                    ids::BTN_PARTY_OPEN,
                    UiNode::new(Role::Button, "Party")
                        .tip("Create or join a persistent party of up to 8 friends"),
                );
            }
            Some(p) => {
                let online = p.members.iter().filter(|m| m.online).count();
                let pill_val = if self.party.conn == PartyConnStatus::Reconnecting {
                    format!("Reconnecting · {}/{MAX_PARTY_MEMBERS}", p.members.len())
                } else {
                    format!("{online}/{MAX_PARTY_MEMBERS} online")
                };
                v.put(
                    ids::BTN_PARTY_OPEN,
                    UiNode::new(Role::Button, format!("Party ({})", p.members.len()))
                        .sel(true)
                        .val(pill_val)
                        .tip("Open Party panel to manage members, leader & invite link"),
                );
            }
        }
    }

    pub(super) fn view_party_banner(&self, v: &mut View) {
        if matches!(self.screen, Screen::Match { .. } | Screen::Replay) {
            return;
        }
        let home = self.screen == Screen::Title;
        if !home {
            self.party_pill(v);
        }
        let Some(p) = &self.party.state else { return };
        if home
            || (self.layout == LayoutMode::Desktop
                && self.screen != Screen::WorldCanvas
                && self.combo().is_none())
        {
            v.put(
                ids::LIST_PARTY_MEMBERS,
                UiNode::new(Role::List, "Party Members")
                    .val(format_members_summary(p, self.party.me))
                    .tip(format_members_sentences(p, self.party.me)),
            );
            v.put(
                ids::BADGE_PARTY_CODE,
                UiNode::new(Role::Badge, "Party Code").val(p.code.0.clone()),
            );
            if !home {
                v.put(
                    ids::BTN_PARTY_COPY_LINK,
                    UiNode::new(Role::Button, "Copy Invite")
                        .tip("Copy clickable party invite link to clipboard"),
                );
            }
        }
    }

    /// 3-2-1 Match-Launch Auto-Follow Banner (shown when a party member announces a match room).
    pub(super) fn view_party_follow(&self, v: &mut View) {
        if !matches!(self.screen, Screen::Title | Screen::Match { sandbox: true }) {
            return;
        }
        let Some(f) = &self.party.follow else {
            return;
        };
        if self.party.game_running() || self.can_watch() {
            if self.can_watch() {
                v.put(ids::BTN_PARTY_WATCH, UiNode::new(Role::Button, "Watch"));
            }
            // They are playing. The next room brings its own countdown.
            v.put(
                ids::PANEL_PARTY_FOLLOW,
                UiNode::new(Role::Panel, "Party Match Running").val(if self.too_late_to_watch() {
                    self.closed_watch_text()
                } else if self
                    .party
                    .state
                    .as_ref()
                    .is_some_and(|p| p.live_watch.is_some())
                {
                    "Live Trial · 5 s behind".to_owned()
                } else {
                    format!(
                        "{} · You join the next one",
                        Status::Match.sentence(&f.leader_name)
                    )
                }),
            );
            return;
        }
        let val = if f.auto_join && self.screen == Screen::Title {
            let secs = f.remaining_ms.div_ceil(1000).clamp(1, 3);
            format!(
                "{} launched Room {} · Joining in {secs}…",
                f.leader_name, f.room.0
            )
        } else {
            format!(
                "{} launched Room {} · Join when ready",
                f.leader_name, f.room.0
            )
        };
        v.put(
            ids::PANEL_PARTY_FOLLOW,
            UiNode::new(Role::Panel, "Party Match Launching").val(val),
        );
        v.put(
            ids::BTN_PARTY_FOLLOW_NOW,
            UiNode::new(Role::Button, "Join Now").tip("Join your party's match room immediately"),
        );
        v.put(
            ids::BTN_PARTY_FOLLOW_CANCEL,
            UiNode::new(Role::Button, "Sit Out")
                .tip("Dismiss this match invite and stay in your party"),
        );
    }

    /// Contents of `modal.party`.
    pub(super) fn view_party_modal(&self, v: &mut View) {
        if self.can_watch() {
            v.put(ids::BTN_PARTY_WATCH, UiNode::new(Role::Button, "Watch"));
        }
        let busy = matches!(
            self.pending(),
            Some(Pending::PartyCreate | Pending::PartyJoin)
        );
        match &self.party.state {
            None => {
                v.put(
                    ids::INPUT_PARTY_NAME,
                    UiNode::new(Role::TextInput, "Display Name")
                        .val(self.party.name_input.clone())
                        .on(!busy)
                        .tip("Your display name shown to party members (1–16 characters)"),
                );
                v.put(
                    ids::BTN_PARTY_CREATE,
                    UiNode::new(
                        Role::Button,
                        if busy && self.party.conn == PartyConnStatus::Creating {
                            "Creating Party…"
                        } else {
                            "Create Party"
                        },
                    )
                    .on(!busy)
                    .tip("Create a new persistent party and get an invite link"),
                );
                v.put(
                    ids::INPUT_PARTY_CODE,
                    UiNode::new(Role::TextInput, "Party Code or Invite Link")
                        .val(self.party.code_input.clone())
                        .on(!busy)
                        .tip("Enter a 13-character party code or paste an invite link"),
                );
                v.put(
                    ids::BTN_PARTY_PASTE_CODE,
                    UiNode::new(Role::Button, "Paste")
                        .on(!busy)
                        .tip("Paste a party code or invite link from clipboard"),
                );
                v.put(
                    ids::BTN_PARTY_JOIN,
                    UiNode::new(
                        Role::Button,
                        if busy && self.party.conn == PartyConnStatus::Connecting {
                            "Joining Party…"
                        } else {
                            "Join Party"
                        },
                    )
                    .on(!busy)
                    .tip("Join an existing party using its 13-character code"),
                );
            }
            Some(p) => {
                let is_leader = self.party.is_leader();
                // The countdown takes the place of the status, so that nothing in the window moves
                // under a finger.
                let countdown = self.party_countdown();
                let status = match countdown {
                    Some((name, secs)) => format!("{name} opened a room · Joining in {secs}…"),
                    None if self.too_late_to_watch() && self.party.game_running() => {
                        self.closed_watch_text()
                    }
                    None if self.can_watch() && p.live_watch.is_some() => {
                        "Live Trial · 5 s behind".to_owned()
                    }
                    None => party_status_text(self.party.conn, p),
                };
                v.put(
                    ids::BADGE_PARTY_STATUS,
                    UiNode::new(Role::Badge, "Status").val(status),
                );
                if countdown.is_some() {
                    v.put(
                        ids::BTN_PARTY_FOLLOW_CANCEL,
                        UiNode::new(Role::Button, "Sit Out")
                            .tip("Dismiss this match invite and stay in your party"),
                    );
                }
                v.put(
                    ids::READOUT_PARTY_CODE,
                    UiNode::new(Role::Readout, "Party Code")
                        .val(p.code.0.clone())
                        .tip("Share this 13-character code or click Copy Invite Link"),
                );
                v.put(
                    ids::BTN_PARTY_COPY_LINK,
                    UiNode::new(Role::Button, "Copy Invite Link")
                        .tip("Copy clickable party invite link to clipboard"),
                );
                // A long press on a phone. Under a mouse the card would cover the party's code
                // whenever the pointer rests on the list.
                let members = UiNode::new(Role::List, "Members")
                    .val(format_members_summary(p, self.party.me));
                v.put(
                    ids::LIST_PARTY_MEMBERS,
                    if self.layout == LayoutMode::CompactTouch {
                        members.tip(format_members_sentences(p, self.party.me))
                    } else {
                        members
                    },
                );
                if is_leader {
                    for (idx, m) in p.members.iter().enumerate() {
                        if Some(m.id) == self.party.me {
                            continue;
                        }
                        let target = format!("member:{}", m.id.0);
                        v.fam(
                            ids::BTN_PARTY_PROMOTE,
                            idx,
                            UiNode::new(Role::Button, format!("Promote {}", m.name))
                                .on(m.online)
                                .target(target.as_str())
                                .tip("Transfer party leadership to this member"),
                        );
                        v.fam(
                            ids::BTN_PARTY_KICK,
                            idx,
                            UiNode::new(Role::Button, format!("Kick {}", m.name))
                                .target(target.as_str())
                                .tip("Remove member and rotate the party code & secret"),
                        );
                    }
                    v.put(
                        ids::TOGGLE_PARTY_OPEN,
                        UiNode::new(Role::Toggle, "Open to Invites")
                            .sel(p.open)
                            .val(on_off(p.open))
                            .tip("Allow new players to join via your party code or invite link"),
                    );
                    v.put(
                        ids::TOGGLE_PARTY_MEMBERS_LAUNCH,
                        UiNode::new(Role::Toggle, "Members Can Launch")
                            .sel(p.members_can_launch)
                            .val(on_off(p.members_can_launch))
                            .tip("Allow any member to broadcast a match room to the party"),
                    );
                }
                if self.practice_friend().is_some() {
                    v.put(
                        ids::BTN_PARTY_JOIN_PRACTICE,
                        UiNode::new(
                            Role::Button,
                            format!("{} · join in", Status::Practice.word()),
                        )
                        .tip("Practice is shared with your party"),
                    );
                }
                match self.party_play() {
                    Some(PartyPlay::Join(room)) => v.put(
                        ids::BTN_PARTY_PLAY,
                        UiNode::new(Role::Button, "Join room")
                            .target(format!("join:{}", room.0))
                            .tip(format!("Go to {}'s room", self.party.host_name())),
                    ),
                    Some(PartyPlay::Open) => v.put(
                        ids::BTN_PARTY_PLAY,
                        UiNode::new(Role::Button, "Play together")
                            .target("open")
                            .tip("Open a room. Everyone in the Lab follows"),
                    ),
                    None => {}
                }
                v.put(
                    ids::BTN_PARTY_LEAVE,
                    UiNode::new(Role::Button, "Leave Party")
                        .tip("Leave this party and clear saved reconnect credentials"),
                );
            }
        }
        v.put(ids::BTN_PARTY_CLOSE, UiNode::new(Role::Button, "Close"));
    }
}

/// Public helper for formatting a party invite code for clipboard copy (used by tests & view).
pub fn normalize_code_for_join(raw: &str) -> Option<PartyCode> {
    let visible = parse_party_invite_input(raw);
    normalize_party_code(&visible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{HeadlessShell, RoomService, Storage};
    use crate::{RoomTransport, UiAction, ids};
    use proto::{PartyMember, PartySecret, derive_party_code};

    #[test]
    fn invite_parser_strips_and_discards_secret() {
        let secret = PartySecret([0x42; 16]);
        let code = derive_party_code(&secret);
        let url = format!(
            "https://artificers.fly.dev/?party={}&secret={}",
            code.0,
            secret.to_hex()
        );
        let visible = parse_party_invite_input(&url);
        assert_eq!(visible, code.0);
        assert!(
            !visible.contains(&secret.to_hex()),
            "visible code input must never retain secret"
        );

        // Fragment `#p=<code>` format (hub-spec §4.3).
        let frag = format!("https://artificers.fly.dev/#p={}", code.0.to_lowercase());
        assert_eq!(parse_party_invite_input(&frag), code.0);
    }

    #[test]
    fn a_long_reason_of_a_browser_is_cut_to_what_fits() {
        let long = format!("Could not create party ({})", "TypeError: ".repeat(30));
        for window in [true, false] {
            let mut sh = HeadlessShell::stub();
            if window {
                sh.model.open_party_modal();
            }
            sh.act(UiAction::Party(PartyUiEvent::Failed(long.clone())));
            let id = if window {
                ids::ERR_PARTY_FAILED
            } else {
                ids::TOAST_PARTY_NOTICE
            };
            let said = sh.snapshot().nodes[&id.id()].label.clone();
            assert!(said.starts_with("Could not create party (TypeError"));
            assert!(said.ends_with('…'), "{said}");
            assert!(said.chars().count() <= crate::model::message_limit(id.0));
        }
    }

    #[test]
    fn a_friend_in_practice_can_be_joined_from_their_entry() {
        let mut sh = leader();
        sh.set_layout(LayoutMode::CompactTouch);
        sh.model.open_party_modal();
        let join = ids::BTN_PARTY_JOIN_PRACTICE.id();
        for presence in [Presence::InLab, Presence::InMatch] {
            mira(&mut sh, presence, false, false);
            assert!(!sh.snapshot().nodes.contains_key(&join), "{presence:?}");
        }
        mira(&mut sh, Presence::InPractice, false, false);
        let snap = sh.snapshot();
        assert_eq!(snap.nodes[&join].label, "Practice · join in");
        let list = &snap.nodes[&ids::LIST_PARTY_MEMBERS.id()];
        assert!(list.value.as_ref().unwrap().contains("Mira [Practice]"));
        let read_out = &list.tooltip.as_ref().unwrap().summary;
        assert!(read_out.contains("Mira is in Practice"), "{read_out}");
        sh.act(UiAction::Click(join.clone()));
        assert_eq!(sh.model.screen(), Screen::Match { sandbox: true });
        assert_eq!(sh.snapshot().open_modals, []);
        sh.act(UiAction::Click(join.clone()));
        assert!(!sh.snapshot().nodes.contains_key(&join));
    }

    fn leader() -> HeadlessShell {
        let mut sh = HeadlessShell::stub();
        for id in [
            ids::STATION_HUB_SIMULATOR,
            ids::BTN_PARTY_OPEN,
            ids::BTN_PARTY_CREATE,
            ids::BTN_PARTY_CLOSE,
        ] {
            sh.act(UiAction::Click(id.id()));
        }
        assert!(sh.model.party.is_leader());
        sh
    }

    #[test]
    fn a_name_typed_in_the_party_form_is_still_there_after_a_reload() {
        use super::super::keys::DISPLAY_NAME;
        let typed = |sh: &mut HeadlessShell, name: Option<&str>, join: bool| {
            for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_PARTY_OPEN] {
                sh.act(UiAction::Click(id.id()));
            }
            let text = |sh: &mut HeadlessShell, id: ids::FixedId, text: &str| {
                sh.act(UiAction::Type {
                    id: id.id(),
                    text: text.into(),
                });
            };
            if let Some(name) = name {
                text(sh, ids::INPUT_PARTY_NAME, name);
            }
            if join {
                text(sh, ids::INPUT_PARTY_CODE, "0000000000002");
                sh.act(UiAction::Click(ids::BTN_PARTY_JOIN.id()));
            } else {
                sh.act(UiAction::Click(ids::BTN_PARTY_CREATE.id()));
            }
        };
        let saved = |sh: &HeadlessShell| sh.storage.load(DISPLAY_NAME);
        for join in [false, true] {
            // A name of one's own, over a saved one or none.
            for before in [None, Some("Ada")] {
                let mut sh = HeadlessShell::stub();
                if let Some(name) = before {
                    sh.storage.save(DISPLAY_NAME, name.as_bytes());
                    sh = sh.reload();
                    assert_eq!(sh.model.profile_name(), name);
                }
                typed(&mut sh, Some(" Mara "), join);
                assert!(sh.model.party().is_some());
                assert_eq!(saved(&sh).as_deref(), Some(&b"Mara"[..]));
                assert_eq!(sh.reload().model.profile_name(), "Mara");
            }
            // Untouched: nothing is written, also for somebody without a saved name.
            let mut sh = HeadlessShell::stub();
            let guest = sh.model.profile_name().to_owned();
            typed(&mut sh, None, join);
            assert!(sh.model.party().is_some());
            assert_eq!((saved(&sh), sh.model.profile_name()), (None, &*guest));
            // Empty: refused, and the name stays.
            let mut sh = HeadlessShell::stub();
            sh.storage.save(DISPLAY_NAME, b"Ada");
            let mut sh = sh.reload();
            typed(&mut sh, Some("  "), join);
            assert!(sh.model.party().is_none());
            assert_eq!(saved(&sh).as_deref(), Some(&b"Ada"[..]));
            assert_eq!(sh.model.profile_name(), "Ada");
        }
    }

    /// Somebody who typed the code of a party whose room is already open.
    fn joined_by_code() -> HeadlessShell {
        let mut sh = HeadlessShell::stub();
        for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_PARTY_OPEN] {
            sh.act(UiAction::Click(id.id()));
        }
        sh.act(UiAction::Type {
            id: ids::INPUT_PARTY_CODE.id(),
            text: "0000000000002".into(),
        });
        sh.act(UiAction::Click(ids::BTN_PARTY_JOIN.id()));
        assert!(sh.model.party().is_some());
        sh
    }

    /// The party window stayed open after the code was accepted, and no countdown ran behind it: the
    /// friends left for their match without the one who had typed the code.
    #[test]
    fn whoever_joins_by_code_is_taken_along_like_everybody_else() {
        let mut sh = joined_by_code();
        assert!(sh.model.modals.is_empty(), "{:?}", sh.model.modals);
        assert!(
            (sh.snapshot().nodes).contains_key(&ids::BTN_PARTY_FOLLOW_CANCEL.id()),
            "the Lab counts down and offers Sit Out"
        );
        sh.tick(FOLLOW_COUNTDOWN_MS + 100);
        assert_eq!(sh.model.screen(), Screen::LobbyRoom);

        // From a workbench only the party window goes. The work stays.
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(ids::BTN_PARTY_OPEN.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_PARTY_CODE.id(),
            text: "0000000000002".into(),
        });
        sh.act(UiAction::Click(ids::BTN_PARTY_JOIN.id()));
        assert!(sh.model.party().is_some() && sh.model.modals.is_empty());
        sh.tick(10_000);
        assert_eq!(sh.model.screen(), Screen::Spellcraft);

        // Whoever makes a party keeps the window with the invite link.
        let mut sh = HeadlessShell::stub();
        for id in [
            ids::STATION_HUB_SIMULATOR,
            ids::BTN_PARTY_OPEN,
            ids::BTN_PARTY_CREATE,
        ] {
            sh.act(UiAction::Click(id.id()));
        }
        assert_eq!(sh.model.modals.last(), Some(&Modal::Party));
    }

    #[test]
    fn the_party_window_counts_down_and_lets_its_reader_sit_out() {
        let open = |sh: &mut HeadlessShell| {
            for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_PARTY_OPEN] {
                sh.act(UiAction::Click(id.id()));
            }
            assert_eq!(sh.model.modals.last(), Some(&Modal::Party));
        };
        let status = |sh: &HeadlessShell| {
            sh.snapshot().nodes[&ids::BADGE_PARTY_STATUS.id()]
                .value
                .clone()
                .unwrap()
        };
        let cancel = ids::BTN_PARTY_FOLLOW_CANCEL.id();
        let mut sh = joined_by_code();
        open(&mut sh);
        assert!(status(&sh).ends_with("opened a room · Joining in 3…"));
        sh.tick(1_100);
        assert!(status(&sh).ends_with("Joining in 2…"), "{}", status(&sh));

        // Sit Out: the window stays, and nobody is taken along later either.
        let mut out = joined_by_code();
        open(&mut out);
        out.act(UiAction::Click(cancel.clone()));
        out.tick(10_000);
        assert_eq!(out.model.screen(), Screen::Title);
        assert_eq!(out.model.modals.last(), Some(&Modal::Party));
        let snap = out.snapshot();
        assert!(!snap.nodes.contains_key(&cancel));
        assert_eq!(snap.nodes[&ids::BTN_PARTY_PLAY.id()].label, "Join room");
        assert!(status(&out).starts_with("Connected"));

        // Writing feedback, or in any other window: as before.
        let mut busy = sh.model.clone();
        busy.set_feedback_active(true);
        assert!(!joins(&busy.party_tick(10_000)));
        for other in [Modal::HubSimulator, Modal::Settings] {
            let mut busy = sh.model.clone();
            busy.open(other);
            assert!(!joins(&busy.party_tick(10_000)), "{other:?}");
        }

        sh.tick(2_000);
        assert_eq!(sh.model.screen(), Screen::LobbyRoom);
        assert!(sh.model.modals.is_empty());
    }

    fn mira(sh: &mut HeadlessShell, presence: Presence, game: bool, watchable: bool) {
        let mut state = sh.model.party().unwrap().clone();
        state.members.retain(|m| m.id != MemberId(9));
        state.members.push(PartyMember {
            id: MemberId(9),
            name: "Mira".into(),
            presence,
            online: true,
        });
        state.game = game.then(|| RoomCode("234567".into()));
        state.watchable = watchable;
        sh.act(UiAction::Party(PartyUiEvent::State(Box::new(state))));
    }

    #[test]
    fn an_outdated_page_offers_a_reload_and_nothing_that_cannot_work() {
        let line = ids::TOAST_LOBBY_OUTDATED.id();
        let reload = ids::BTN_PAGE_RELOAD.id();
        let shows = |sh: &HeadlessShell, id: &QaId| sh.snapshot().nodes.contains_key(id);
        let mut sh = leader();
        sh.model.can_reload = true;
        mira(&mut sh, Presence::InMatch, true, true);
        assert!(shows(&sh, &ids::BTN_PARTY_WATCH.id()));
        assert!(!shows(&sh, &line) && !shows(&sh, &reload));

        sh.act(UiAction::Outdated);
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        assert!(!shows(&sh, &line), "nothing lies over a window");
        sh.model.modals.clear();
        // The match her friends play, and then their next room with its countdown.
        for presence in [Presence::InMatch, Presence::AtStation(0)] {
            mira(&mut sh, presence, true, presence == Presence::InMatch);
            sh.tick(60_000);
            assert!(shows(&sh, &line) && shows(&sh, &reload), "{presence:?}");
            for id in [
                ids::BTN_PARTY_WATCH,
                ids::PANEL_PARTY_FOLLOW,
                ids::BTN_PARTY_FOLLOW_NOW,
            ] {
                assert!(!shows(&sh, &id.id()), "{presence:?} {id:?}");
            }
            assert!(sh.model.party_play().is_none());
        }
        assert!(!sh.model.party_should_launch_relay());
        assert!(sh.model.room().is_none(), "nobody took them along");

        // Its windows say why they cannot help. A direct connection needs no server.
        for (open, confirm, error, direct) in [
            (
                Modal::LobbyCreate,
                ids::BTN_CREATE_CONFIRM,
                ids::ERR_CREATE_SERVER_FAILED,
                ids::BTN_CREATE_P2P_HOST,
            ),
            (
                Modal::LobbyJoin,
                ids::BTN_JOIN_CONFIRM,
                ids::ERR_JOIN_NOT_FOUND,
                ids::BTN_JOIN_P2P_JOIN,
            ),
        ] {
            sh.model.open(open);
            let nodes = sh.snapshot().nodes;
            assert!(!nodes[&confirm.id()].enabled, "{open:?}");
            assert!(nodes[&direct.id()].enabled, "{open:?}");
            assert!(nodes[&error.id()].error_text.is_some(), "{open:?}");
            assert!(!nodes.contains_key(&reload), "{open:?}: only in the Lab");
            sh.model.close(open);
        }
        // The desktop game has no page to reload, and can try again.
        sh.model.can_reload = false;
        sh.model.open(Modal::LobbyCreate);
        assert!(sh.snapshot().nodes[&ids::BTN_CREATE_CONFIRM.id()].enabled);
        sh.model.close(Modal::LobbyCreate);
        assert!(shows(&sh, &line) && !shows(&sh, &reload));
        sh.model.can_reload = true;
        sh.act(UiAction::Click(reload));
        assert_eq!(sh.effects.last(), Some(&UiEffect::ReloadPage));

        // A server lets the page in after all.
        let lobby = crate::model::hud::tests::two_player_lobby();
        sh.model.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(proto::SeatId(0)),
        });
        sh.model.go_title();
        assert!(!shows(&sh, &line));

        // The party's server alone was older for a moment.
        let refused = PartyUiEvent::Error(PartyErrorCode::VersionMismatch);
        sh.act(UiAction::Party(refused));
        assert!(shows(&sh, &line));
        let state = Box::new(sh.model.party().unwrap().clone());
        let member_id = sh.model.party_member_id().unwrap();
        sh.act(UiAction::Party(PartyUiEvent::Welcome { member_id, state }));
        assert!(!shows(&sh, &line));
    }

    #[test]
    fn a_watch_press_survives_only_the_timeout_of_its_own_room() {
        for (layout, before, after) in [
            (
                LayoutMode::CompactTouch,
                proto::LiveWatch::All,
                proto::LiveWatch::Desktop,
            ),
            (
                LayoutMode::Desktop,
                proto::LiveWatch::Desktop,
                proto::LiveWatch::Closed,
            ),
        ] {
            let mut sh = leader();
            sh.set_layout(layout);
            mira(&mut sh, Presence::InMatch, true, true);
            let mut state = sh.model.party().unwrap().clone();
            state.live_watch = Some(before);
            sh.act(UiAction::Party(PartyUiEvent::State(Box::new(
                state.clone(),
            ))));
            let held = sh.model.begin_watch_press().unwrap();
            state.live_watch = Some(after);
            sh.act(UiAction::Party(PartyUiEvent::State(Box::new(
                state.clone(),
            ))));
            let mut m = sh.model.clone();
            m.end_watch_press();
            m.update(UiAction::Tick { dt_ms: 999 });
            assert!(m.can_watch());
            m.update(UiAction::Tick { dt_ms: 1 });
            assert!(!m.can_watch());
            assert_eq!(
                m.closed_watch_text(),
                "Mira is in a match · You join the next one"
            );
            if after == proto::LiveWatch::Closed {
                m.update(UiAction::Tick { dt_ms: 73_999 });
                assert!(!m.almost_over());
                m.update(UiAction::Tick { dt_ms: 1 });
                assert_eq!(m.closed_watch_text(), "Almost over · you join the next one");
            }
            for change in 0..4 {
                let mut m = sh.model.clone();
                let mut new = state.clone();
                match change {
                    0 => new.game = None,
                    1 => {
                        new.game = Some(RoomCode("ABC234".into()));
                        new.live_watch = Some(proto::LiveWatch::All);
                    }
                    2 => new.watchable = false,
                    _ => {}
                }
                let ev = if change == 3 {
                    PartyUiEvent::Reconnecting
                } else {
                    PartyUiEvent::State(Box::new(new))
                };
                m.update(UiAction::Party(ev));
                assert!(!m.watch_press_current(&held));
                assert!(m.party.watch_down.is_none());
                assert_eq!(m.party.watch_grace_ms, 0);
            }
            sh.tick(1500);
            assert!(sh.model.watch_press_current(&held));
            let effects = sh.model.update(UiAction::Click(ids::BTN_PARTY_WATCH.id()));
            assert!(
                effects
                    .iter()
                    .any(|e| matches!(e,UiEffect::WatchRoom{code,..} if code==&held))
            );
        }
    }

    #[test]
    fn a_late_friend_gets_the_next_room_instead_of_a_watch_button() {
        let mut sh = leader();
        mira(&mut sh, Presence::InMatch, true, true);
        let mut state = sh.model.party().unwrap().clone();
        for (window, desktop, phone) in [
            (proto::LiveWatch::All, true, true),
            (proto::LiveWatch::Desktop, true, false),
            (proto::LiveWatch::Closed, false, false),
        ] {
            state.live_watch = Some(window);
            sh.act(UiAction::Party(PartyUiEvent::State(Box::new(
                state.clone(),
            ))));
            sh.tick(1000);
            for (layout, show) in [
                (crate::LayoutMode::Desktop, desktop),
                (crate::LayoutMode::CompactTouch, phone),
            ] {
                sh.set_layout(layout);
                assert_eq!(sh.model.can_watch(), show);
                let s = sh.snapshot();
                assert_eq!(s.nodes.contains_key(&ids::BTN_PARTY_WATCH.id()), show);
                if !show {
                    assert_eq!(
                        s.nodes[&ids::PANEL_PARTY_FOLLOW.id()].value.as_deref(),
                        Some("Mira is in a match · You join the next one")
                    );
                }
            }
        }
    }

    #[test]
    fn a_split_trial_is_not_offered_again_when_the_party_connects() {
        let mut sh = leader();
        sh.act(UiAction::TrialUnconfirmed(RoomCode("234567".into())));
        mira(&mut sh, Presence::ReadingSummary, true, true);
        assert!(sh.model.party.follow.is_none());
        assert!(!matches!(sh.model.party_play(), Some(PartyPlay::Join(_))));
        assert!(!joins(&sh.model.party_tick(5_000)));
        let mut next = sh.model.party().unwrap().clone();
        next.game = Some(RoomCode("234568".into()));
        next.watchable = false;
        sh.act(UiAction::Party(PartyUiEvent::State(Box::new(next))));
        assert!(joins(&sh.model.party_tick(5_000)));
    }

    #[test]
    fn summary_does_not_block_play_or_offer_a_finished_game() {
        let mut sh = leader();
        sh.model.open_party_modal();
        mira(&mut sh, Presence::InMatch, true, true);
        assert!(sh.model.can_watch());
        assert!(sh.model.party_play().is_none());
        mira(&mut sh, Presence::ReadingSummary, false, false);
        assert!(!sh.model.can_watch());
        assert!(matches!(sh.model.party_play(), Some(PartyPlay::Open)));
        mira(
            &mut sh,
            Presence::AtStation(Presence::STATION_SIMULATOR),
            true,
            false,
        );

        assert!(matches!(sh.model.party_play(), Some(PartyPlay::Join(_))));
        mira(&mut sh, Presence::InMatch, true, true);
        assert!(sh.model.can_watch());
        assert!(sh.model.party_play().is_none());
    }

    #[test]
    fn watch_and_join_never_stand_side_by_side() {
        for (presence, watch) in [
            (Presence::InMatch, true),
            (Presence::Watching, true),
            (Presence::InLab, false),
            (Presence::AtStation(Presence::STATION_SIMULATOR), false),
        ] {
            let mut sh = leader();
            mira(&mut sh, presence, true, true);
            assert_eq!(sh.model.can_watch(), watch, "{presence:?}");
            let join = matches!(sh.model.party_play(), Some(PartyPlay::Join(_)));
            assert_eq!(join, !watch, "{presence:?}");
        }
    }

    fn joins(effects: &[UiEffect]) -> bool {
        effects
            .iter()
            .any(|e| matches!(e, UiEffect::JoinRoom { .. }))
    }

    fn publishes(effect: &UiEffect) -> bool {
        matches!(
            effect,
            UiEffect::Party(PartyOp::AnnounceGame { .. } | PartyOp::ClearGame { .. })
        )
    }

    #[test]
    fn entering_an_outside_code_or_restoring_an_admin_seat_never_shares_the_room() {
        let mut sh = leader();
        sh.act(UiAction::Key("KeyJ".into()));
        sh.act(UiAction::Type {
            id: ids::INPUT_JOIN_ROOM_CODE.id(),
            text: "234567".into(),
        });
        sh.act(UiAction::Click(ids::BTN_JOIN_CONFIRM.id()));
        assert_eq!(sh.model.screen(), Screen::LobbyRoom);
        assert!(sh.model.party().unwrap().game.is_none());
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        let restored = sh
            .rooms
            .create("Host", sim::MatchMode::Duel, RoomTransport::Relay);
        for action in restored {
            sh.act(action);
        }
        assert!(sh.model.room.as_ref().unwrap().is_admin());
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(!sh.effects.iter().any(publishes));
    }

    #[test]
    fn a_host_can_announce_and_clear_only_the_room_created_for_this_party() {
        let mut sh = leader();
        sh.act(UiAction::Key("KeyC".into()));
        sh.act(UiAction::Click(ids::BTN_CREATE_CONFIRM.id()));
        let code = sh.model.room.as_ref().unwrap().lobby.room.clone();
        assert_eq!(sh.model.party().unwrap().game.as_ref(), Some(&code));
        let mut changed = sh.model.clone();
        let mut state = changed.party().unwrap().clone();
        state.game = Some(RoomCode("345678".into()));
        changed.update(UiAction::Party(PartyUiEvent::State(Box::new(state))));
        let leave = changed.update(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(
            !leave.iter().any(publishes),
            "another member replaced the slot"
        );
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(sh.model.party().unwrap().game.is_none());
        assert_eq!(sh.effects.iter().filter(|e| publishes(e)).count(), 2);
    }

    /// The rules of a finished match go to the one room that "New Room" makes after it. That room failed, and the
    /// next Quick Duel got its finale, its rules and its map without anybody choosing them.
    #[test]
    fn a_failed_new_room_leaves_nothing_behind_for_the_next_duel() {
        use crate::model::hud::tests::two_player_lobby;
        use crate::model::live_mode::LiveMode;
        let mut sh = leader();
        let mut state = sh.model.party().unwrap().clone();
        state.members.push(PartyMember {
            id: MemberId(9),
            name: "Mira".into(),
            presence: Presence::InLab,
            online: true,
        });
        let map = sh.model.catalog().arenas.last().unwrap().1.to_bytes();
        let map = sim::BlobHash::of(&map);
        let storm = Some(sim::Calamity::AlchemicalStorm);
        let m = &mut sh.model;
        m.update(UiAction::Party(PartyUiEvent::State(Box::new(state))));

        // What a new room is asked to play, and where.
        let opens = |m: &mut crate::UiModel| {
            let mut lobby = two_player_lobby();
            lobby.started = false;
            let out = m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(proto::SeatId(0)),
            });
            let rules = out.iter().find_map(|e| match e {
                UiEffect::Lobby(proto::LobbyOp::SetConfig(c)) => Some(c.clone()),
                _ => None,
            });
            let level = out.iter().find_map(|e| match e {
                UiEffect::Lobby(proto::LobbyOp::SetLevel(l)) => Some(*l),
                _ => None,
            });
            (rules, level)
        };
        let creates = |out: &[UiEffect]| {
            out.iter().find_map(|e| match e {
                UiEffect::CreateRoom { mode, .. } => Some(*mode),
                _ => None,
            })
        };

        let mut ended = two_player_lobby();
        LiveMode::Crown.set(&mut ended.config);
        ended.config.sudden_death.calamity = storm;
        ended.config.hp = 77;
        ended.level = Some(map);
        m.update(UiAction::RoomJoined {
            lobby: Box::new(ended),
            seat: Some(proto::SeatId(0)),
        });
        m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
            outcome: Some(sim::Outcome::Draw),
            rows: vec![],
            highlight: None,
            cast_log: vec![],
            has_replay: false,
            knockout_without_line: false,
            gave_up: false,
            why: None,
        })));
        m.update(UiAction::Tick { dt_ms: 600 });
        let out = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert_eq!(creates(&out), Some(sim::MatchMode::Live));
        m.update(UiAction::CreateFailed);
        let shown =
            |m: &crate::UiModel| m.view().nodes[&ids::SELECT_CREATE_MODE.id()].value.clone();
        assert_eq!(shown(m).as_deref(), Some(LiveMode::Crown.name()));

        // Once more, and once more after that failed too: the same rules on the same map.
        for failures in 0..2 {
            let mut m = m.clone();
            for _ in 0..failures {
                m.update(UiAction::Click(ids::BTN_CREATE_RETRY.id()));
                m.update(UiAction::CreateFailed);
            }
            let out = m.update(UiAction::Click(ids::BTN_CREATE_RETRY.id()));
            assert_eq!(creates(&out), Some(sim::MatchMode::Live));
            let (rules, level) = opens(&mut m);
            let rules = rules.expect("the last match's rules");
            assert_eq!(rules.sudden_death.calamity, storm, "{failures}");
            assert_eq!(LiveMode::of(&rules), Some(LiveMode::Crown));
            assert_eq!((rules.hp, level), (77, Some(map)));
        }

        // Given up, in either way.
        for give_up in [
            UiAction::Click(ids::BTN_CREATE_CANCEL.id()),
            UiAction::Key("Escape".into()),
        ] {
            let mut m = m.clone();
            m.update(give_up.clone());
            assert!(m.view().open_modals.is_empty(), "{give_up:?}");
            m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));

            // Create Room starts with the player's own choice again.
            let mut window = m.clone();
            window.update(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
            assert_eq!(shown(&window).as_deref(), Some("Quick Duel (1v1)"));

            let play = |m: &mut crate::UiModel, id: ids::FixedId| {
                let out = m.update(UiAction::Click(id.id()));
                assert_eq!(creates(&out), Some(sim::MatchMode::Duel), "{give_up:?}");
            };
            play(&mut m, ids::BTN_TITLE_QUICK_DUEL);
            // A duel that fails is tried again as a duel.
            let mut again = m.clone();
            again.update(UiAction::CreateFailed);
            assert_eq!(shown(&again).as_deref(), Some("Quick Duel (1v1)"));
            play(&mut again, ids::BTN_CREATE_RETRY);
            for mut m in [m, again] {
                // Nothing is asked for: the room keeps the rules and the map it opened with.
                assert_eq!(opens(&mut m), (None, None), "{give_up:?}");
                let rules = &m.room().unwrap().lobby.config;
                assert_eq!(*rules, sim::MatchConfig::duel());
                assert_eq!(rules.sudden_death.calamity, Some(sim::Calamity::LavaTide));
            }
        }
    }

    #[test]
    fn delayed_creation_requires_the_same_party_permission_and_host_seat() {
        let mut sh = leader();
        let mut state = sh.model.party().unwrap().clone();
        state.members.push(PartyMember {
            id: MemberId(9),
            name: "Guest".into(),
            presence: Presence::InLab,
            online: true,
        });
        sh.model
            .update(UiAction::Party(PartyUiEvent::State(Box::new(
                state.clone(),
            ))));
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        let create = sh
            .model
            .update(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        assert!(create.iter().any(|e| matches!(
            e,
            UiEffect::CreateRoom {
                transport: RoomTransport::Relay,
                ..
            }
        )));
        let joined = sh
            .rooms
            .create("Host", sim::MatchMode::Duel, RoomTransport::Relay)
            .remove(0);
        let mut host = sh.model.clone();
        assert!(host.update(joined.clone()).iter().any(publishes));
        assert!(
            !host.update(joined.clone()).iter().any(publishes),
            "duplicate Welcome"
        );
        let mut other_party = state.clone();
        other_party.code = derive_party_code(&PartySecret([0x44; 16]));
        let mut revoked = state.clone();
        revoked.leader = MemberId(9);
        revoked.members_can_launch = false;
        state.game = Some(RoomCode("345678".into()));
        for change in [
            UiAction::Party(PartyUiEvent::Welcome {
                member_id: other_party.leader,
                state: Box::new(other_party),
            }),
            UiAction::Party(PartyUiEvent::State(Box::new(revoked))),
            UiAction::Party(PartyUiEvent::State(Box::new(state))),
            UiAction::Party(PartyUiEvent::Kicked),
            UiAction::CreateFailed,
        ] {
            let mut model = sh.model.clone();
            model.update(change);
            assert!(!model.update(joined.clone()).iter().any(publishes));
        }
        let UiAction::RoomJoined { lobby, .. } = joined else {
            panic!("expected RoomJoined")
        };
        for seat in [None, Some(sim::SeatId(1))] {
            let mut model = sh.model.clone();
            let out = model.update(UiAction::RoomJoined {
                lobby: lobby.clone(),
                seat,
            });
            assert!(!out.iter().any(publishes));
        }
    }

    #[test]
    fn removed_before_first_render_clears_the_pending_join_or_create() {
        for pending in [Pending::PartyJoin, Pending::PartyCreate] {
            let mut sh = HeadlessShell::stub();
            sh.model.set_pending(pending);
            sh.act(UiAction::Party(PartyUiEvent::Kicked));
            assert!(sh.model.pending().is_none());
            assert!(sh.model.party().is_none());
            assert!(
                sh.snapshot()
                    .nodes
                    .contains_key(&ids::TOAST_PARTY_NOTICE.id())
            );
            sh.tick(super::super::TOAST_MS + 1);
            assert!(sh.settled());
        }
    }

    #[test]
    fn follow_banner_counts_down_3_2_1_and_auto_joins_leaving_party_intact() {
        let mut sh = HeadlessShell::stub();
        let code = derive_party_code(&PartySecret([0x33; 16]));
        let state = PartyState {
            watchable: false,
            live_watch: None,
            code,
            leader: MemberId(1),
            members: vec![
                PartyMember {
                    id: MemberId(1),
                    name: "Morgana".into(),
                    presence: Presence::InLab,
                    online: true,
                },
                PartyMember {
                    id: MemberId(2),
                    name: "Hecate".into(),
                    presence: Presence::InLab,
                    online: true,
                },
            ],
            open: true,
            members_can_launch: true,
            lab: None,
            practice: None,
            game: Some(RoomCode("234567".into())),
        };
        sh.act(UiAction::Party(PartyUiEvent::Welcome {
            member_id: MemberId(2),
            state: Box::new(state),
        }));
        // F8 can open the private form on the floor with no in-game modal.
        let mut writing = sh.model.clone();
        let remaining = writing.party_follow_remaining_ms();
        assert!(remaining.is_some());
        writing.set_feedback_active(true);
        assert!(!joins(&writing.party_tick(60_000)));
        assert_eq!(writing.party_follow_remaining_ms(), remaining);
        writing.set_feedback_active(false);
        writing.party_tick(1);
        assert_ne!(writing.party_follow_remaining_ms(), remaining);
        // The server can replace a newer invitation with one we already
        // dismissed. The intermediate room must not stay actionable.
        let mut changed = sh.model.clone();
        let mut incoming = changed.party().unwrap().clone();
        changed.update(UiAction::Click(ids::BTN_PARTY_FOLLOW_CANCEL.id()));
        let dismissed = incoming.clone();
        incoming.game = Some(RoomCode("345678".into()));
        changed.update(UiAction::Party(PartyUiEvent::State(Box::new(incoming))));
        assert!(changed.party.follow.is_some());
        changed.update(UiAction::Party(PartyUiEvent::State(Box::new(dismissed))));
        assert!(changed.party.follow.is_none());
        assert!(changed.accept_party_follow().is_empty());
        let mut delayed = sh.model.clone();
        delayed.update(UiAction::Party(PartyUiEvent::Reconnecting));
        assert!(delayed.accept_party_follow().is_empty());

        // Model a worker that revoked the membership while the renderer
        // was frozen longer than the pending follow countdown.
        struct Revoked;
        impl crate::shell::PartyService for Revoked {
            fn op(&mut self, _: &PartyOp) -> Vec<UiAction> {
                Vec::new()
            }
            fn tick(&mut self) -> Vec<UiAction> {
                vec![UiAction::Party(PartyUiEvent::Kicked)]
            }
            fn busy(&self) -> bool {
                false
            }
        }
        let mut thaw = HeadlessShell {
            model: sh.model.clone(),
            rooms: sh.rooms.clone(),
            storage: sh.storage.clone(),
            sim: sh.sim.clone(),
            party: Revoked,
            effects: Vec::new(),
            clipboard: None,
            external_clipboard: false,
        };
        thaw.tick(10_000);
        assert!(thaw.model.party().is_none());
        assert!(
            !thaw
                .effects
                .iter()
                .any(|e| matches!(e, UiEffect::JoinRoom { .. }))
        );
        // A countdown the player cannot see must not discard a recipe,
        // dismiss a modal or interrupt a practice cast.
        for screen in [
            Screen::Spellcraft,
            Screen::WorldCanvas,
            Screen::PixelWardrobe,
            Screen::Match { sandbox: true },
        ] {
            let mut busy = sh.model.clone();
            busy.screen = screen;
            assert!(!joins(&busy.party_tick(10_000)));
            assert_eq!(busy.screen(), screen);
            assert_eq!(busy.party_follow_remaining_ms(), Some(3_000));
        }
        let mut reading = sh.model.clone();
        reading.open(super::super::Modal::HubSimulator);
        assert!(!joins(&reading.party_tick(10_000)));
        assert_eq!(reading.party_follow_remaining_ms(), Some(3_000));
        let snap = sh.snapshot();
        assert_eq!(
            snap.nodes[&ids::PANEL_PARTY_FOLLOW.id()].value.as_deref(),
            Some("Morgana launched Room 234567 · Joining in 3…")
        );
        sh.tick(1100);
        assert_eq!(
            sh.snapshot().nodes[&ids::PANEL_PARTY_FOLLOW.id()]
                .value
                .as_deref(),
            Some("Morgana launched Room 234567 · Joining in 2…")
        );
        sh.tick(1000);
        assert_eq!(
            sh.snapshot().nodes[&ids::PANEL_PARTY_FOLLOW.id()]
                .value
                .as_deref(),
            Some("Morgana launched Room 234567 · Joining in 1…")
        );
        sh.tick(1000);
        let joined = sh.snapshot();
        assert_eq!(joined.active_screen, ids::SCREEN_LOBBY_ROOM.id());
        assert_eq!(
            joined.nodes[&ids::BADGE_LOBBY_ROOM_CODE.id()]
                .value
                .as_deref(),
            Some("234567")
        );
        assert!(sh.model.party().is_some(), "party persists into room");

        // Leaving the lobby returns to Title with the party intact!
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(
            !sh.effects.iter().any(publishes),
            "a follower does not own the game slot"
        );
        assert_eq!(sh.snapshot().active_screen, ids::SCREEN_TITLE.id());
        assert!(
            sh.model.party().is_some(),
            "party must remain intact after leaving match/lobby"
        );
    }

    /// Friends in one party on a real party server and real rooms, without a network. Each has
    /// their own UI model; effects become messages as the client sends them.
    struct Friends {
        ui: Vec<super::super::UiModel>,
        party: proto::PartyCore,
        rooms: Vec<(RoomCode, proto::RoomCore)>,
        /// The room (index into `rooms`) and connection of each friend.
        at: Vec<Option<(usize, proto::ConnId)>>,
        fresh: u8,
        now: u64,
        /// Server version from before `LeaveSeat` meant anything in a lobby.
        old_server: bool,
        failed: Vec<(usize, proto::ErrorCode)>,
        /// Effects still to send, in order, and whether somebody is sending them.
        queue: std::collections::VecDeque<(usize, UiEffect)>,
        sending: bool,
    }

    impl Friends {
        fn new(names: &[&str]) -> Friends {
            let cfg = proto::PartyConfig::from_secret(PartySecret([7; 16]));
            let mut f = Friends {
                ui: Vec::new(),
                party: proto::PartyCore::new(cfg),
                rooms: Vec::new(),
                at: Vec::new(),
                fresh: 0,
                now: 0,
                old_server: false,
                failed: Vec::new(),
                queue: std::collections::VecDeque::new(),
                sending: false,
            };
            for name in names {
                f.arrive(name);
            }
            f
        }

        fn bytes(&mut self) -> [u8; 16] {
            self.fresh += 1;
            [self.fresh; 16]
        }

        /// Somebody opens the party link in a new page.
        fn arrive(&mut self, name: &str) -> usize {
            let mut m = HeadlessShell::stub().model;
            m.profile_name = name.into();
            self.ui.push(m);
            self.at.push(None);
            let i = self.ui.len() - 1;
            let fresh = self.bytes();
            let hello = proto::PartyClientMsg::Hello {
                proto: proto::PARTY_PROTO_VERSION,
                code: derive_party_code(&PartySecret([7; 16])),
                token: None,
                secret: None,
                name: name.into(),
            };
            let outs = self
                .party
                .handle(self.now, proto::ConnId(i as u16), hello, fresh);
            self.party_out(outs);
            i
        }

        fn party_out(&mut self, outs: Vec<proto::PartyOut>) {
            for o in outs {
                let proto::PartyOut::Send(to, msg) = o else {
                    continue;
                };
                let ev = match msg {
                    proto::PartyServerMsg::Welcome {
                        member_id, state, ..
                    } => PartyUiEvent::Welcome {
                        member_id,
                        state: Box::new(state),
                    },
                    proto::PartyServerMsg::State(s) => PartyUiEvent::State(Box::new(s)),
                    _ => continue,
                };
                self.act(to.0 as usize, UiAction::Party(ev));
            }
        }

        fn room_out(&mut self, room: usize, outs: Vec<proto::Out>) {
            for o in outs {
                let proto::Out::Send(to, msg) = o else {
                    continue;
                };
                let Some(i) = self.at.iter().position(|a| *a == Some((room, to))) else {
                    continue;
                };
                match msg {
                    proto::ServerMsg::Welcome { lobby, seat, .. } => self.act(
                        i,
                        UiAction::RoomJoined {
                            lobby: Box::new(lobby),
                            seat,
                        },
                    ),
                    proto::ServerMsg::LobbyState(l) => {
                        self.act(i, UiAction::LobbyChanged(Box::new(l)));
                    }
                    proto::ServerMsg::Error { code } => {
                        self.failed.push((i, code));
                        self.at[i] = None;
                        self.act(i, UiAction::JoinFailed(code));
                    }
                    _ => {}
                }
            }
        }

        fn enter(&mut self, i: usize, room: usize, name: &str) {
            let conn = proto::ConnId(100 + u16::from(self.fresh));
            let fresh = self.bytes();
            self.at[i] = Some((room, conn));
            let hello = proto::ClientMsg::Hello {
                proto: proto::PROTO_VERSION,
                sim_id: 1,
                room: self.rooms[room].0.clone(),
                token: None,
                name: name.into(),
                role: proto::Role::Player,
                resume_seq: None,
            };
            let outs = self.rooms[room].1.handle(self.now, conn, hello, fresh);
            self.room_out(room, outs);
        }

        fn act(&mut self, i: usize, action: UiAction) {
            for e in self.ui[i].update(action) {
                self.queue.push_back((i, e));
            }
            if std::mem::replace(&mut self.sending, true) {
                return;
            }
            while let Some((i, e)) = self.queue.pop_front() {
                self.effect(i, e);
            }
            self.sending = false;
        }

        fn effect(&mut self, i: usize, e: UiEffect) {
            use proto::{ActivityKind::Game, ClientMsg, PartyClientMsg as M};
            match e {
                UiEffect::LeaveRoom => {
                    let Some((room, conn)) = self.at[i].take() else {
                        return;
                    };
                    let lobby = self.rooms[room].1.lobby();
                    let seat = lobby.seats.iter().position(|s| s.owner == Some(conn));
                    if let Some(s) = seat.filter(|_| !lobby.started && !self.old_server) {
                        let msg = ClientMsg::LeaveSeat(sim::SeatId(s as u8));
                        let outs = self.rooms[room].1.handle(self.now, conn, msg, [0; 16]);
                        self.room_out(room, outs);
                    }
                    let outs = self.rooms[room].1.closed(self.now, conn);
                    self.room_out(room, outs);
                }
                UiEffect::CreateRoom { name, .. } => {
                    let code = RoomCode(format!("23456{}", self.rooms.len() + 2));
                    let cfg = proto::RoomConfig::new(code.clone(), proto::RoomKind::Relay);
                    self.rooms.push((code, proto::RoomCore::new(cfg)));
                    self.enter(i, self.rooms.len() - 1, &name);
                }
                UiEffect::JoinRoom { code, name } => {
                    let room = self.rooms.iter().position(|r| r.0 == code).unwrap();
                    self.enter(i, room, &name);
                }
                UiEffect::Party(op) => {
                    let msg = match op {
                        PartyOp::SetPresence(p) => M::SetPresence(p),
                        PartyOp::AnnounceGame { room, replacing } => M::AnnounceActivity {
                            kind: Game,
                            room,
                            replacing,
                        },
                        PartyOp::ClearGame { room } => M::ClearActivity { kind: Game, room },
                        _ => return,
                    };
                    let fresh = self.bytes();
                    let conn = proto::ConnId(i as u16);
                    let outs = self.party.handle(self.now, conn, msg, fresh);
                    self.party_out(outs);
                }
                _ => {}
            }
        }

        fn click(&mut self, i: usize, id: ids::FixedId) {
            let node = self.ui[i].view().nodes.get(&id.id()).cloned();
            assert!(node.is_some_and(|n| n.enabled), "{id:?} for friend {i}");
            self.act(i, UiAction::Click(id.id()));
        }

        /// A second at a time, so that the party server's limits see real time.
        fn wait(&mut self, seconds: u32) {
            for _ in 0..seconds {
                self.now += 1_000;
                for i in 0..self.ui.len() {
                    self.act(i, UiAction::Tick { dt_ms: 1_000 });
                    let ping = proto::PartyClientMsg::Ping;
                    let conn = proto::ConnId(i as u16);
                    self.party.handle(self.now, conn, ping, [0; 16]);
                }
            }
        }

        fn open_room(&mut self, i: usize) {
            self.click(i, ids::STATION_HUB_SIMULATOR);
            self.click(i, ids::BTN_TITLE_CREATE_ROOM);
            self.click(i, ids::BTN_CREATE_CONFIRM);
        }

        /// Everyone in friend `i`'s room is ready and the admin starts.
        fn play(&mut self, i: usize) {
            use proto::{ClientMsg::Lobby, LobbyOp};
            let room = self.at[i].unwrap().0;
            let level = sim::BlobHash(1);
            let conns: Vec<_> = self
                .at
                .iter()
                .flatten()
                .filter(|a| a.0 == room)
                .map(|a| a.1)
                .collect();
            let lobby = self.rooms[room].1.lobby();
            let admin = lobby.seats[usize::from(lobby.admin.0)].owner.unwrap();
            let mut ops = vec![(admin, LobbyOp::SetLevel(level))];
            for c in conns {
                ops.push((c, LobbyOp::BlobOk(level)));
                ops.push((c, LobbyOp::SetReady(true)));
            }
            ops.push((admin, LobbyOp::Start));
            for (c, op) in ops {
                self.now += 100;
                let outs = self.rooms[room].1.handle(self.now, c, Lobby(op), [9; 16]);
                self.room_out(room, outs);
            }
            let lobby = self.rooms[room].1.lobby();
            assert!(lobby.started, "{lobby:?}");
            for i in self.inside(room) {
                self.act(i, UiAction::LobbyChanged(Box::new(lobby.clone())));
            }
        }

        fn inside(&self, room: usize) -> Vec<usize> {
            (0..self.at.len())
                .filter(|&i| self.at[i].is_some_and(|a| a.0 == room))
                .collect()
        }

        fn over(&mut self, i: usize, decided: bool) {
            let facts = crate::PostMatchFacts {
                cast_log: Vec::new(),
                gave_up: false,
                why: None,
                has_replay: false,
                knockout_without_line: false,
                outcome: decided.then_some(sim::Outcome::Draw),
                rows: Vec::new(),
                highlight: None,
            };
            self.act(i, UiAction::MatchOver(Box::new(facts)));
        }

        fn banner(&self, i: usize) -> Option<String> {
            let v = self.ui[i].view();
            v.nodes.get(&ids::PANEL_PARTY_FOLLOW.id())?.value.clone()
        }

        fn started_match(names: &[&str]) -> Friends {
            let mut f = Friends::new(names);
            f.open_room(0);
            f.wait(4);
            assert_eq!(f.inside(0).len(), names.len());
            f.play(0);
            f.wait(1);
            f
        }
    }

    #[test]
    fn three_friends_play_two_matches_in_a_row() {
        for old_server in [false, true] {
            let mut f = Friends::started_match(&["Mara", "Theo", "Nina"]);
            f.old_server = old_server;
            // Nina gives up first and stays on her summary; then the match ends.
            f.over(2, false);
            f.wait(2);
            f.over(0, true);
            f.over(1, true);
            f.wait(1);
            // Theo goes to the Lab. Nobody sends him back into the finished match.
            f.click(1, ids::BTN_POST_MAIN_MENU);
            f.wait(8);
            assert_eq!((f.at[1], f.banner(1)), (None, None));
            // Mara's New Room brings Theo along; Nina reads on, and joins with one tap.
            f.click(0, ids::BTN_POST_REMATCH);
            f.wait(4);
            assert_eq!(f.inside(1), [0, 1]);
            let v = f.ui[2].view();
            assert_eq!(v.nodes[&ids::BTN_POST_REMATCH.id()].label, "Join Room");
            assert_eq!(
                v.nodes[&ids::BADGE_POST_HIGHLIGHT.id()].label,
                "Mara opened the next room"
            );
            f.click(2, ids::BTN_POST_REMATCH);
            assert_eq!(f.inside(1), [0, 1, 2]);
            f.play(0);
            f.wait(1);
            assert!(
                f.ui.iter()
                    .all(|m| m.screen() == Screen::Match { sandbox: false })
            );
            assert!(f.failed.is_empty(), "{:?}", f.failed);
        }
    }

    #[test]
    fn two_new_rooms_at_once_become_one() {
        for (first, second) in [(0, 1), (1, 0)] {
            let mut f = Friends::started_match(&["Mara", "Theo"]);
            f.over(0, true);
            f.over(1, true);
            f.wait(1);
            // Both messages leave before either friend hears of the other's room.
            let before = f.ui[second].clone();
            f.click(first, ids::BTN_POST_REMATCH);
            let state = f.ui[second].party().unwrap().clone();
            f.ui[second] = before;
            f.click(second, ids::BTN_POST_REMATCH);
            f.act(
                second,
                UiAction::Party(PartyUiEvent::State(Box::new(state))),
            );
            f.wait(5);
            assert_eq!(f.inside(1), [0, 1]);
            assert!(f.inside(2).is_empty());
        }
    }

    #[test]
    fn a_friend_who_arrives_during_a_match_waits_for_the_next() {
        let mut f = Friends::started_match(&["Mara", "Theo"]);
        let nina = f.arrive("Nina");
        f.wait(10);
        assert_eq!(f.at[nina], None);
        assert_eq!(
            f.banner(nina).as_deref(),
            Some("Mara is in a match · You join the next one")
        );
        assert!(
            !f.ui[nina]
                .view()
                .nodes
                .contains_key(&ids::BTN_PARTY_FOLLOW_NOW.id())
        );
        f.over(0, true);
        f.over(1, true);
        f.wait(1);
        assert_eq!(f.banner(nina), None);
        f.click(1, ids::BTN_POST_REMATCH);
        assert_eq!(
            f.banner(nina).as_deref(),
            Some("Theo launched Room 234563 · Joining in 3…")
        );
        f.wait(4);
        assert_eq!(f.inside(1), [1, 2]);
        assert!(f.failed.is_empty());
    }

    #[test]
    fn the_next_room_of_an_outside_match_stays_private() {
        // Theo plays in a stranger's room while his party has none, then opens a new one.
        let mut f = Friends::new(&["Mara", "Theo"]);
        let cfg = proto::RoomConfig::new(RoomCode("ABC234".into()), proto::RoomKind::Relay);
        f.rooms
            .push((RoomCode("ABC234".into()), proto::RoomCore::new(cfg)));
        f.enter(1, 0, "Theo");
        let stranger = f.at.len();
        f.at.push(None);
        f.ui.push(HeadlessShell::stub().model);
        f.enter(stranger, 0, "Stranger");
        f.play(1);
        f.over(1, true);
        f.wait(1);
        f.click(1, ids::BTN_POST_REMATCH);
        for _ in 0..5 {
            f.act(1, UiAction::Tick { dt_ms: 1_000 });
        }
        assert_eq!(f.inside(1), [1]);
        assert_eq!(f.ui[0].party().unwrap().game, None);
        assert_eq!(f.banner(0), None);
        // The same when the party has a room of its own meanwhile: that one stays, and Theo's
        // private room is not given up for it.
        f.open_room(0);
        for _ in 0..5 {
            f.act(1, UiAction::Tick { dt_ms: 1_000 });
        }
        assert_eq!(f.ui[0].party().unwrap().game, Some(f.rooms[2].0.clone()));
        assert_eq!(f.inside(1), [1]);
    }

    #[test]
    fn the_last_one_out_closes_the_party_room_and_nobody_is_asked_back() {
        let mut f = Friends::new(&["Mara", "Theo", "Nina"]);
        f.open_room(0);
        f.wait(2);
        f.click(2, ids::BTN_PARTY_FOLLOW_CANCEL);
        f.wait(2);
        assert_eq!(f.inside(0), [0, 1]);
        // The host leaves for good. Theo is host now and can start without her.
        f.click(0, ids::BTN_LOBBY_LEAVE);
        let toast = f.ui[1].view().nodes[&ids::TOAST_LOBBY_HOST_LEFT.id()].clone();
        assert!(format!("{toast:?}").contains("You are the host now"));
        f.wait(5);
        assert_eq!((f.inside(0), f.banner(0)), (vec![1], None));
        assert!(f.ui[1].room().unwrap().is_admin());
        assert!(
            f.ui[0].party().unwrap().game.is_some(),
            "Theo still waits there"
        );
        f.click(1, ids::BTN_LOBBY_LEAVE);
        f.wait(5);
        assert!(f.ui[0].party().unwrap().game.is_none());
        assert!(f.at.iter().all(Option::is_none));
    }

    #[test]
    fn a_leader_who_goes_on_in_another_tab_keeps_the_room_for_the_party() {
        for replaced in [true, false] {
            let mut f = Friends::new(&["Mara", "Theo"]);
            f.open_room(0);
            f.wait(1);
            f.click(1, ids::BTN_PARTY_FOLLOW_CANCEL);
            assert_eq!(f.inside(0), [0], "alone in the party's room");
            let out = f.ui[0].update(if replaced {
                UiAction::RoomReplacedInAnotherTab
            } else {
                UiAction::Click(ids::BTN_LOBBY_LEAVE.id())
            });
            let cleared =
                (out.iter()).any(|e| matches!(e, UiEffect::Party(PartyOp::ClearGame { .. })));
            assert_eq!(cleared, !replaced);
            assert!(f.ui[0].room().is_none());
            assert_eq!(f.banner(0), None, "not asked back at once");
        }
    }

    #[test]
    fn a_dropped_presence_is_sent_again() {
        let mut f = Friends::new(&["Mara", "Theo"]);
        let seen = |f: &Friends| f.ui[1].party().unwrap().members[0].presence;
        // Quicker than the server takes: it keeps an early answer.
        for _ in 0..5 {
            f.click(0, ids::STATION_HUB_CRAFTING);
            f.click(0, ids::BTN_CRAFT_CANCEL);
        }
        assert_ne!(seen(&f), Presence::InLab);
        f.wait(3);
        assert_eq!(seen(&f), Presence::InLab);
    }

    #[test]
    fn someone_at_a_workbench_hears_of_the_room_and_keeps_the_draft() {
        let mut f = Friends::new(&["Mara", "Theo"]);
        f.click(1, ids::STATION_HUB_CRAFTING);
        f.wait(1);
        f.open_room(0);
        let toast = f.ui[1].view().nodes[&ids::TOAST_PARTY_NOTICE.id()].clone();
        assert!(format!("{toast:?}").contains("Mara opened a room · Return to the Lab to join"));
        f.wait(10);
        assert_eq!((f.ui[1].screen(), f.at[1]), (Screen::Spellcraft, None));
        f.click(1, ids::BTN_CRAFT_CANCEL);
        f.wait(4);
        assert_eq!(f.inside(0), [0, 1]);
    }

    #[test]
    fn a_party_of_three_is_offered_the_party_mode_until_someone_picks_another() {
        for (names, want) in [
            (&["Mara", "Theo"][..], "Quick Duel (1v1)"),
            (&["Mara", "Theo", "Nina"], "Arcane Party (FFA)"),
        ] {
            let mut f = Friends::new(names);
            let mode = |f: &Friends| {
                let v = f.ui[0].view();
                v.nodes[&ids::SELECT_CREATE_MODE.id()].value.clone()
            };
            f.click(0, ids::STATION_HUB_SIMULATOR);
            f.click(0, ids::BTN_TITLE_CREATE_ROOM);
            assert_eq!(mode(&f).as_deref(), Some(want));
            let pick = UiAction::Select {
                id: ids::SELECT_CREATE_MODE.id(),
                option: "Squad Skirmish (2v2)".into(),
            };
            f.act(0, pick);
            f.click(0, ids::BTN_CREATE_CANCEL);
            f.click(0, ids::STATION_HUB_SIMULATOR);
            f.click(0, ids::BTN_TITLE_CREATE_ROOM);
            assert_eq!(mode(&f).as_deref(), Some("Squad Skirmish (2v2)"));
        }
    }

    #[test]
    fn the_party_panel_opens_a_room_for_everyone_and_brings_back_who_sat_out() {
        let mut f = Friends::new(&["Mara", "Theo", "Nina"]);
        let open_panel = |f: &mut Friends, i| {
            f.click(i, ids::STATION_HUB_SIMULATOR);
            f.click(i, ids::BTN_PARTY_OPEN);
        };
        let label = |f: &Friends, i: usize| {
            let v = f.ui[i].view();
            v.nodes
                .get(&ids::BTN_PARTY_PLAY.id())
                .map(|n| n.label.clone())
        };
        open_panel(&mut f, 0);
        assert_eq!(label(&f, 0).as_deref(), Some("Play together"));
        f.click(0, ids::BTN_PARTY_PLAY);
        assert_eq!(f.inside(0), [0]);
        f.click(2, ids::BTN_PARTY_FOLLOW_CANCEL);
        f.wait(4);
        assert_eq!(f.inside(0), [0, 1]);
        assert_eq!(f.banner(2), None);
        // Nina changes her mind.
        open_panel(&mut f, 2);
        assert_eq!(label(&f, 2).as_deref(), Some("Join room"));
        f.click(2, ids::BTN_PARTY_PLAY);
        assert_eq!(f.inside(0), [0, 1, 2]);
        // In the room, and for a friend outside while the match runs, there is nothing to press.
        f.click(1, ids::BTN_LOBBY_LEAVE);
        f.wait(1);
        f.play(0);
        f.wait(2);
        open_panel(&mut f, 1);
        assert_eq!(label(&f, 1), None);
        assert!(f.failed.is_empty());
    }

    #[test]
    fn a_new_room_keeps_the_rules_and_the_map() {
        let mut f = Friends::started_match(&["Mara", "Theo"]);
        let map = {
            let cat = &f.ui[0].cat;
            sim::BlobHash::of(&cat.arenas.last().unwrap().1.to_bytes())
        };
        for known in [true, false] {
            let mut m = f.ui[1].clone();
            let room = m.room.as_mut().unwrap();
            room.lobby.level = Some(if known { map } else { sim::BlobHash(99) });
            room.lobby.config.phase_ticks.action = Some(2_400);
            room.lobby.config.sudden_death.start_round = 3;
            let rules = room.lobby.config.clone();
            f.ui[1] = m;
            f.over(1, true);
            f.wait(1);
            let made = f.ui[1].update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
            assert!(
                made.iter()
                    .any(|e| matches!(e, UiEffect::CreateRoom { .. }))
            );
            let mut shell = HeadlessShell::stub();
            let joined = shell
                .rooms
                .create("Theo", rules.mode, RoomTransport::Relay)
                .remove(0);
            let out = f.ui[1].update(joined);
            let sent = |want: &dyn Fn(&proto::LobbyOp) -> bool| {
                out.iter()
                    .any(|e| matches!(e, UiEffect::Lobby(op) if want(op)))
            };
            assert_eq!(sent(&|op| *op == proto::LobbyOp::SetLevel(map)), known);
            assert!(sent(&|op| matches!(op, proto::LobbyOp::SetConfig(c)
                if c.phase_ticks == rules.phase_ticks
                    && c.sudden_death == rules.sudden_death
                    && c.mode == rules.mode)));
            // Back to a finished match for the second round.
            f = Friends::started_match(&["Mara", "Theo"]);
        }
    }
}

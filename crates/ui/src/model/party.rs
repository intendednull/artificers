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
use super::{Modal, NodeExt, Pending, Screen, UiModel, View, on_off};
use crate::ids::{self, QaId};
use crate::{LayoutMode, PartyConnStatus, PartyOp, PartyUiEvent, Role, UiEffect, UiNode};

/// Countdown length (ms) for the 3-2-1 party match-launch auto-follow banner.
pub const FOLLOW_COUNTDOWN_MS: u32 = 3_000;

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
    pub conn: PartyConnStatus,
    pub me: Option<MemberId>,
    pub state: Option<PartyState>,
    pub name_input: String,
    /// Visible join input (never stores a `PartySecret` — any stray `secret=` is discarded on parse).
    pub code_input: String,
    pub follow: Option<FollowPrompt>,
    /// Room code the user explicitly clicked "Sit Out" on (prevents re-prompting for the same room).
    dismissed_game: Option<RoomCode>,
    /// Set when the player clicks `Sit Out`: disables auto-join for all subsequent party launches
    /// until the player manually clicks `Join Now` or leaves/rejoins the party.
    follow_opted_out: bool,
    last_sent_presence: Option<Presence>,
    launch: Option<GameLaunch>,
}

impl PartyUiState {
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

/// Human-readable presence badge text (`In Hub`, `In Lobby`, `Crafting`, `Practice`, `In Match`, `Away`).
pub fn presence_label(presence: Presence, online: bool) -> &'static str {
    if !online {
        return "Away";
    }
    match presence {
        Presence::InLab => "In Hub",
        Presence::AtStation(0) => "In Lobby",
        Presence::AtStation(_) => "Crafting",
        Presence::InPractice => "Practice",
        Presence::InMatch => "In Match",
        Presence::Away => "Away",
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
        PartyErrorCode::VersionMismatch => "Client version mismatch with party relay",
        PartyErrorCode::RateLimited => "Too many party requests — wait a moment",
        PartyErrorCode::TooLarge | PartyErrorCode::Malformed => "Invalid party request",
        PartyErrorCode::CannotKickSelf => "You cannot kick yourself — use Leave Party",
    }
}

fn format_members_summary(p: &PartyState, me: Option<MemberId>) -> String {
    p.members
        .iter()
        .map(|m| {
            let crown = if m.id == p.leader { "[Leader] " } else { "" };
            let you = if Some(m.id) == me { " (You)" } else { "" };
            let pres = presence_label(m.presence, m.online);
            format!("{crown}{}{you} [{pres}]", m.name)
        })
        .collect::<Vec<_>>()
        .join(" · ")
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
        self.party.conn == PartyConnStatus::Connected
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
                self.profile_name = name.clone();
                self.clear_errs("err.party.");
                self.party.conn = PartyConnStatus::Creating;
                self.set_pending(Pending::PartyCreate);
                vec![UiEffect::Party(PartyOp::Create { name })]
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
                        self.profile_name = name.clone();
                        self.party.code_input = code.0.clone();
                        self.clear_errs("err.party.");
                        self.party.conn = PartyConnStatus::Connecting;
                        self.set_pending(Pending::PartyJoin);
                        vec![UiEffect::Party(PartyOp::Join {
                            code,
                            name,
                            secret: None,
                        })]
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
            "btn.party.leave" => {
                self.party.conn = PartyConnStatus::Disconnected;
                self.party.me = None;
                self.party.state = None;
                self.party.follow = None;
                self.party.dismissed_game = None;
                self.party.follow_opted_out = false;
                self.party.last_sent_presence = None;
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                }
                self.clear_errs("err.party.");
                vec![UiEffect::Party(PartyOp::Leave)]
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
        // Keep the invitation until the viewer returns. A hidden countdown
        // must never pull the player out of a recording.
        if self.screen == Screen::Replay || self.party.conn != PartyConnStatus::Connected {
            return Vec::new();
        }
        if matches!(self.screen, Screen::Match { sandbox: false }) {
            self.party.follow = None;
            return Vec::new();
        }
        // Never count down behind an editor, another room or an obscuring
        // modal. In Practice a deliberate Join Now is still available.
        if self.feedback_active
            || self.screen != Screen::Title
            || !self.modals.is_empty()
            || self.pending().is_some()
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

    fn accept_party_follow(&mut self) -> Vec<UiEffect> {
        // Never pull the player out of a real live match.
        if matches!(self.screen, Screen::Match { sandbox: false }) {
            self.party.follow = None;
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
        match ev {
            PartyUiEvent::Welcome { member_id, state } => {
                if matches!(
                    self.pending(),
                    Some(Pending::PartyCreate | Pending::PartyJoin)
                ) {
                    self.pending = None;
                }
                self.party.conn = PartyConnStatus::Connected;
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
                self.party.follow = None;
                self.party.launch = None;
                self.party.dismissed_game = None;
                self.party.follow_opted_out = false;
                self.party.last_sent_presence = None;
                if matches!(ended, PartyUiEvent::Kicked) {
                    self.toast(ids::TOAST_PARTY_NOTICE, "You were removed from the party");
                }
                Vec::new()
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
                if self.modals.contains(&Modal::Party) {
                    self.reject(ids::ERR_PARTY_FAILED, msg);
                } else {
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
                self.party.follow = None;
                self.party.dismissed_game = None;
                self.party.follow_opted_out = false;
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
        let Some(p) = &self.party.state else {
            self.party.follow = None;
            return;
        };
        let Some(raw_game) = p.game.as_ref() else {
            self.party.follow = None;
            self.party.dismissed_game = None;
            return;
        };
        // Defense in depth: reject malformed room codes from PartyState.game.
        let Some(game) = normalize_activity_room_code(&raw_game.0) else {
            self.party.follow = None;
            return;
        };
        // Already in this game room, already in a real match, or explicitly dismissed.
        let in_same_room = self.room.as_ref().is_some_and(|r| r.lobby.room == game);
        let in_live_match = matches!(self.screen, Screen::Match { sandbox: false });
        if in_same_room || in_live_match || self.party.dismissed_game.as_ref() == Some(&game) {
            self.party.follow = None;
            return;
        }
        let leader_name = p
            .members
            .iter()
            .find(|m| m.id == p.leader)
            .map_or_else(|| "Party".to_owned(), |m| m.name.clone());
        if let Some(f) = &mut self.party.follow
            && f.room == game
        {
            f.leader_name = leader_name;
            return;
        }
        let auto_join = !self.party.follow_opted_out;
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
        // Following another player, changing rooms and ordinary rematches
        // (LeaveRoom + CreateRoom) are not requests to launch a party game.
        if effects
            .iter()
            .any(|e| matches!(e, UiEffect::LeaveRoom | UiEffect::JoinRoom { .. }))
        {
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
                        && self.party().and_then(|p| p.game.as_ref()) == replacing.as_ref()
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
            || self.party().and_then(|p| p.game.as_ref()) != replacing.as_ref()
            || replacing.as_ref() == Some(&code)
        {
            return Vec::new();
        }
        let replacing = replacing.clone();
        if let Some(launch) = &mut self.party.launch {
            launch.stage = LaunchStage::Announced(code.clone());
        }
        vec![UiEffect::Party(PartyOp::AnnounceGame {
            room: code,
            replacing,
        })]
    }

    /// Called when leaving a room (`go_title`): leaves the party intact, and clears `party.game`
    /// if we launched it.
    pub(super) fn party_on_room_left(
        &mut self,
        old: Option<(RoomKind, RoomCode)>,
    ) -> Vec<UiEffect> {
        let mut out = Vec::new();
        if let Some(launch) = self.party.launch.take()
            && self.party.same_membership(&launch)
            && let LaunchStage::Announced(hosted) = launch.stage
            && let Some((RoomKind::Relay, code)) = old
            && hosted == code
            && self.party.conn == PartyConnStatus::Connected
            && self.party.can_launch()
            && self.party.state.as_ref().and_then(|p| p.game.as_ref()) == Some(&code)
        {
            out.push(UiEffect::Party(PartyOp::ClearGame { room: code }));
        }
        out
    }

    /// Syncs our screen presence to the party socket when connected and changed.
    pub(super) fn party_on_screen_changed(&mut self) -> Vec<UiEffect> {
        if matches!(self.screen, Screen::Match { sandbox: false }) {
            self.party.follow = None;
        }
        if self.party.conn != PartyConnStatus::Connected || self.party.state.is_none() {
            return Vec::new();
        }
        let want = screen_presence(self.screen);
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
                    .val(format_members_summary(p, self.party.me)),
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
                v.put(
                    ids::BADGE_PARTY_STATUS,
                    UiNode::new(Role::Badge, "Status").val(party_status_text(self.party.conn, p)),
                );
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
                v.put(
                    ids::LIST_PARTY_MEMBERS,
                    UiNode::new(Role::List, "Members")
                        .val(format_members_summary(p, self.party.me)),
                );
                if is_leader {
                    for (idx, m) in p.members.iter().enumerate() {
                        if Some(m.id) == self.party.me {
                            continue;
                        }
                        v.fam(
                            ids::BTN_PARTY_PROMOTE,
                            idx,
                            UiNode::new(Role::Button, format!("Promote {}", m.name))
                                .on(m.online)
                                .tip("Transfer party leadership to this member"),
                        );
                        v.fam(
                            ids::BTN_PARTY_KICK,
                            idx,
                            UiNode::new(Role::Button, format!("Kick {}", m.name))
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
    use crate::shell::{HeadlessShell, RoomService};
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
    fn presence_badges_match_spec() {
        assert_eq!(presence_label(Presence::InLab, true), "In Hub");
        assert_eq!(presence_label(Presence::AtStation(0), true), "In Lobby");
        assert_eq!(presence_label(Presence::AtStation(1), true), "Crafting");
        assert_eq!(presence_label(Presence::InPractice, true), "Practice");
        assert_eq!(presence_label(Presence::InMatch, true), "In Match");
        assert_eq!(presence_label(Presence::InLab, false), "Away");
        assert_eq!(presence_label(Presence::Away, true), "Away");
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
        assert!(writing.party_tick(60_000).is_empty());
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
            assert!(busy.party_tick(10_000).is_empty());
            assert_eq!(busy.screen(), screen);
            assert_eq!(busy.party_follow_remaining_ms(), Some(3_000));
        }
        let mut reading = sh.model.clone();
        reading.open(super::super::Modal::HubSimulator);
        assert!(reading.party_tick(10_000).is_empty());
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
}

//! The headless shell (tech §10.1): executes [`UiEffect`]s against small service traits and
//! feeds the results back to the model as [`UiAction`]s.
//!
//! The stubs here are deliberately simple and deterministic:
//! - [`LoopbackRooms`]: an in-memory lobby with scripted error paths (stands in for the
//!   `Loopback` `RoomCore` and a fake relay until F1 lands; F1's `RoomCore` is the source of truth
//!   for lobby behaviour).
//! - [`MemStorage`]: a map.
//! - [`ScriptedSim`]: HUD facts from a scripted turn machine, testbox and live-physics read-outs
//!   (stands in for the real `sim` until A2 exposes read views).
//!
//! Scripted relay behaviour, for suites:
//!
//! | Input | Result |
//! | :--- | :--- |
//! | create with `relay_up = false` | `CreateFailed` |
//! | join `234567` | joins a room hosted by "Host" |
//! | join `FFFFFF` / `PPPPPP` | `RoomFull` / `InProgress` |
//! | join anything else | `RoomNotFound` |
//! | P2P invite / answer codes | `arp1-invite-<n>` / `arp1-answer-<n>`; anything else is malformed; `arp1-answer-ice` fails ICE |

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use proto::{
    ActivityKind, BotKind, ConnId, LevelAck, LobbyOp, LobbySeat, LobbyState, PartyClientMsg,
    PartyConfig, PartyCore, PartyErrorCode, PartyOut, PartySecret, PartyServerMsg, Presence,
    RoomCode, SeatKind,
};
use sim::{Act, ArtificerId, MatchConfig, MatchMode, Outcome, SeatId, TeamId, TurnPhase};

use crate::catalog::Catalog;
use crate::model::Screen;
use crate::{
    CastLogEntry, HudArtificer, HudFacts, P2pError, P2pEvent, P2pOp, PartyOp, PartyUiEvent,
    PostMatchFacts, PostMatchRow, ReplayFacts, ReplayOp, ReplaySpeed, RoomTransport, StorageOp,
    TestboxOp, TransportState, UiAction, UiEffect, UiModel, UiSnapshot, ids,
};

/// Upper bound on actions processed per [`HeadlessShell::act`], so a feedback loop between the
/// model and a service cannot hang a walker.
const MAX_CASCADE: usize = 256;

/// Lobby and transport service.
pub trait RoomService {
    fn watch(&mut self, _code: &RoomCode, _name: &str) -> Vec<UiAction> {
        vec![UiAction::JoinFailed(proto::ErrorCode::CannotWatch)]
    }
    fn create(&mut self, name: &str, mode: MatchMode, transport: RoomTransport) -> Vec<UiAction>;
    fn join(&mut self, code: &RoomCode, name: &str) -> Vec<UiAction>;
    fn lobby(&mut self, op: &LobbyOp) -> Vec<UiAction>;
    /// Supplies the canonical `LevelBlob` bytes for a custom level identified by `doc_hash`
    /// before `lobby(&LobbyOp::SetLevel(doc_hash))` runs.
    fn register_level(&mut self, _doc_hash: sim::BlobHash, _blob: Vec<u8>) {}
    fn leave(&mut self);
    fn p2p(&mut self, op: &P2pOp) -> Vec<UiAction>;
    /// Time passing (peer acks, scripted handshakes).
    fn tick(&mut self) -> Vec<UiAction>;
    /// The room, if any (for the sim service).
    fn state(&self) -> Option<&LobbyState>;
    /// Work in flight that will produce actions on a later tick.
    fn busy(&self) -> bool;
    /// The room's match ended; it returns to staging (rematch).
    fn match_ended(&mut self);
}

/// Persistence.
pub trait Storage {
    fn save(&mut self, key: &str, bytes: &[u8]);
    fn load(&self, key: &str) -> Option<Vec<u8>>;
    fn delete(&mut self, key: &str);
    fn profile(&mut self, op: crate::ProfileOp) -> Vec<UiAction>;
}

/// The sim side: matches, sandbox, testbox, editor physics.
pub trait SimService {
    fn start_match(&mut self, lobby: &LobbyState, local: Option<SeatId>);
    fn start_sandbox(&mut self);
    /// Starts a local sandbox with the full resolved [`sim::MatchStart`] (active spellbook, arena).
    fn start_sandbox_local(&mut self, _start: &sim::MatchStart, _blobs: &[Vec<u8>], _name: &str) {
        self.start_sandbox();
    }
    /// Applies a Trial Lab sandbox control (no cooldowns, paint material, spawn dummy, reset).
    fn sandbox_op(&mut self, _op: crate::SandboxOp) {}
    /// Paints live cells onto the Trial Lab arena canvas.
    fn paint_world(&mut self, _cells: &[crate::PaintedCell]) {}
    fn act(&mut self, act: Act);
    fn concede(&mut self) -> Vec<UiAction>;
    fn testbox(&mut self, op: &TestboxOp) -> Vec<UiAction>;
    fn level_physics(&mut self, running: bool);
    fn stop(&mut self);
    fn tick(&mut self, dt_ms: u32) -> Vec<UiAction>;
    fn replay(&mut self, op: &ReplayOp) -> Vec<UiAction> {
        let _ = op;
        Vec::new()
    }
}

/// Global persistent party service (`Party-2`, hub-spec §4).
pub trait PartyService {
    fn op(&mut self, op: &PartyOp) -> Vec<UiAction>;
    fn tick(&mut self) -> Vec<UiAction>;
    fn busy(&self) -> bool;
}

/// Deterministic in-memory party service backed by a real `proto::PartyCore` (for headless suites
/// and the browser stub walker).
///
/// Scripted join codes:
/// - `0000000000002`: joins a 2-member party (you as leader + `Hecate` crafting + room `234567`).
/// - `000000000000F`: `PartyFull`.
/// - `000000000000C`: `PartyClosed`.
/// - anything else: `PartyNotFound`.
#[derive(Clone, Debug)]
pub struct LoopbackParty {
    core: Option<PartyCore>,
    me: ConnId,
    nonce: u8,
    now: u64,
}

impl Default for LoopbackParty {
    fn default() -> Self {
        Self {
            core: None,
            me: ConnId(0),
            nonce: 0,
            now: 0,
        }
    }
}

impl LoopbackParty {
    fn fresh(&mut self) -> [u8; 16] {
        self.nonce = self.nonce.wrapping_add(1);
        let mut b = [0u8; 16];
        for (i, slot) in b.iter_mut().enumerate() {
            *slot = self.nonce.wrapping_mul(29).wrapping_add(i as u8 + 1);
        }
        b
    }

    fn map_outs(&self, outs: Vec<PartyOut>) -> Vec<UiAction> {
        let mut actions = Vec::new();
        for o in outs {
            if let PartyOut::Send(to, msg) = o
                && to == self.me
            {
                match msg {
                    PartyServerMsg::Welcome {
                        member_id, state, ..
                    } => {
                        actions.push(UiAction::Party(PartyUiEvent::Welcome {
                            member_id,
                            state: Box::new(state),
                        }));
                    }
                    PartyServerMsg::State(state) => {
                        actions.push(UiAction::Party(PartyUiEvent::State(Box::new(state))));
                    }
                    PartyServerMsg::CodeRotated { code, .. } => {
                        actions.push(UiAction::Party(PartyUiEvent::CodeRotated { code }));
                    }
                    PartyServerMsg::Kicked => {
                        actions.push(UiAction::Party(PartyUiEvent::Kicked));
                    }
                    PartyServerMsg::Error { code } => {
                        actions.push(UiAction::Party(PartyUiEvent::Error(code)));
                    }
                    PartyServerMsg::WatchProof { .. }
                    | PartyServerMsg::ActivityResolved { .. }
                    | PartyServerMsg::Draining
                    | PartyServerMsg::Pong => {}
                }
            }
        }
        actions
    }

    pub fn leave(&mut self) {
        self.core = None;
    }
}

impl PartyService for LoopbackParty {
    fn op(&mut self, op: &PartyOp) -> Vec<UiAction> {
        self.now = self.now.saturating_add(50);
        match op {
            PartyOp::Create { name } => {
                let secret = PartySecret(self.fresh());
                let cfg = PartyConfig::from_secret(secret.clone());
                let code = cfg.code.clone();
                let mut core = PartyCore::new(cfg);
                self.me = ConnId(1);
                let fresh = self.fresh();
                let outs = core.handle(
                    self.now,
                    self.me,
                    PartyClientMsg::Hello {
                        proto: proto::PARTY_PROTO_VERSION,
                        code,
                        token: None,
                        secret: Some(secret),
                        name: name.clone(),
                    },
                    fresh,
                );
                self.core = Some(core);
                self.map_outs(outs)
            }
            PartyOp::Join { code, name, .. } => match code.0.as_str() {
                "0000000000002" => {
                    let secret = PartySecret([0x22; 16]);
                    let cfg = PartyConfig::from_secret(secret.clone());
                    let actual_code = cfg.code.clone();
                    let mut core = PartyCore::new(cfg);
                    self.me = ConnId(1);
                    let f1 = self.fresh();
                    let _ = core.handle(
                        self.now,
                        self.me,
                        PartyClientMsg::Hello {
                            proto: proto::PARTY_PROTO_VERSION,
                            code: actual_code.clone(),
                            token: None,
                            secret: Some(secret),
                            name: name.clone(),
                        },
                        f1,
                    );
                    let f2 = self.fresh();
                    let _ = core.handle(
                        self.now,
                        ConnId(2),
                        PartyClientMsg::Hello {
                            proto: proto::PARTY_PROTO_VERSION,
                            code: actual_code,
                            token: None,
                            secret: None,
                            name: "Hecate".into(),
                        },
                        f2,
                    );
                    let f3 = self.fresh();
                    let _ = core.handle(
                        self.now,
                        ConnId(2),
                        PartyClientMsg::SetPresence(Presence::AtStation(
                            Presence::STATION_CRAFTING,
                        )),
                        f3,
                    );
                    let f4 = self.fresh();
                    let _ = core.handle(
                        self.now,
                        ConnId(2),
                        PartyClientMsg::AnnounceActivity {
                            kind: ActivityKind::Game,
                            room: RoomCode("234567".into()),
                            replacing: None,
                        },
                        f4,
                    );
                    let state = core.state();
                    let member_id = state.leader;
                    self.core = Some(core);
                    vec![UiAction::Party(PartyUiEvent::Welcome {
                        member_id,
                        state: Box::new(state),
                    })]
                }
                "000000000000F" => vec![UiAction::Party(PartyUiEvent::Error(
                    PartyErrorCode::PartyFull,
                ))],
                "000000000000C" => vec![UiAction::Party(PartyUiEvent::Error(
                    PartyErrorCode::PartyClosed,
                ))],
                _ => vec![UiAction::Party(PartyUiEvent::Error(
                    PartyErrorCode::PartyNotFound,
                ))],
            },
            PartyOp::Leave => {
                self.core = None;
                Vec::new()
            }
            _ => {
                let msg = match op {
                    PartyOp::SetName(n) => PartyClientMsg::SetName(n.clone()),
                    PartyOp::SetPresence(p) => PartyClientMsg::SetPresence(*p),
                    PartyOp::AnnounceGame { room, replacing } => PartyClientMsg::AnnounceActivity {
                        kind: ActivityKind::Game,
                        room: room.clone(),
                        replacing: replacing.clone(),
                    },
                    PartyOp::ClearGame { room } => PartyClientMsg::ClearActivity {
                        kind: ActivityKind::Game,
                        room: room.clone(),
                    },
                    PartyOp::Kick(id) => PartyClientMsg::Kick(*id),
                    PartyOp::TransferLeader(id) => PartyClientMsg::TransferLeader(*id),
                    PartyOp::SetOpen(open) => PartyClientMsg::SetOpen(*open),
                    PartyOp::SetMembersCanLaunch(allow) => {
                        PartyClientMsg::SetMembersCanLaunch(*allow)
                    }
                    PartyOp::Create { .. } | PartyOp::Join { .. } | PartyOp::Leave => {
                        unreachable!()
                    }
                };
                let fresh = self.fresh();
                let now = self.now;
                let me = self.me;
                let Some(core) = &mut self.core else {
                    return Vec::new();
                };
                let outs = core.handle(now, me, msg, fresh);
                self.map_outs(outs)
            }
        }
    }

    fn tick(&mut self) -> Vec<UiAction> {
        Vec::new()
    }

    fn busy(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// Stubs

#[derive(Clone, Debug, Default)]
pub struct MemStorage(pub BTreeMap<String, Vec<u8>>);

impl Storage for MemStorage {
    fn save(&mut self, key: &str, bytes: &[u8]) {
        self.0.insert(key.to_owned(), bytes.to_vec());
    }
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        self.0.get(key).cloned()
    }
    fn delete(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn profile(&mut self, op: crate::ProfileOp) -> Vec<UiAction> {
        use crate::{ProfileEvent as E, ProfileOp as P};
        // The scripted shell exercises all choices without a file dialog or disk.
        vec![UiAction::Profile(match op {
            P::Inspect => E::Status {
                state: "Practice profile".into(),
                counts: "1 book · 1 outfit · 2 maps".into(),
                spare: true,
                recoverable: true,
                allow_fresh: true,
                files: true,
            },
            P::DownloadOriginal => E::Message("Original download started.".into()),
            P::Recover => E::Message("Session saved.".into()),
            P::Pick => E::Preview("1 book · 1 outfit · 1 map · 0 skipped".into()),
            P::Browse(_) => E::Library {
                entry: "1 / 2   ·   Aqueduct".into(),
                action: "Swap into Map 1".into(),
            },
            P::Export => E::Notice("Backup ready".into()),
            P::Merge | P::Replace | P::Restore => E::Message("Loaded".into()),
            P::Cancel => return vec![],
        })]
    }
}

/// In-memory lobby (see the module docs).
#[derive(Clone, Debug)]
pub struct LoopbackRooms {
    /// When `false`, relay rooms fail to create (`err.create.server_failed`).
    pub relay_up: bool,
    room: Option<LobbyState>,
    me: ConnId,
    level: sim::BlobHash,
    hosting_p2p: bool,
    /// Ticks until pending level acks resolve.
    ack_wait: u8,
    /// Ticks until a P2P guest's handshake completes.
    guest_wait: u8,
    /// Display name passed to `P2pOp::GenerateAnswer`.
    guest_name: Option<String>,
    invites: u32,
}

impl LoopbackRooms {
    pub fn new(level: sim::BlobHash) -> LoopbackRooms {
        LoopbackRooms {
            relay_up: true,
            room: None,
            me: ConnId(1),
            level,
            hosting_p2p: false,
            ack_wait: 0,
            guest_wait: 0,
            guest_name: None,
            invites: 0,
        }
    }

    fn seat(name: &str, kind: SeatKind, team: u8, owner: Option<ConnId>) -> LobbySeat {
        LobbySeat {
            name: name.to_owned(),
            team: TeamId(team),
            ready: matches!(kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical)),
            kind,
            spellbook: None,
            skin: None,
            tombstone: sim::TombstoneMask::SOLID,
            owner,
            level_ack: LevelAck::Ok,
        }
    }

    fn new_room(&self, code: &str, mode: MatchMode) -> LobbyState {
        LobbyState {
            room: RoomCode(code.to_owned()),
            seats: Vec::new(),
            config: MatchConfig {
                mode,
                ..MatchConfig::duel()
            },
            level: Some(self.level),
            admin: SeatId(0),
            started: false,
            llm_think_s: proto::DEFAULT_LLM_THINK_S,
        }
    }

    fn changed(&self) -> Vec<UiAction> {
        let mut out: Vec<UiAction> = self
            .room
            .iter()
            .map(|l| UiAction::LobbyChanged(Box::new(l.clone())))
            .collect();
        // The relay announces each LLM Harness Slot's claim token to the admin (PROTO 2).
        if let Some(l) = &self.room
            && self.is_admin()
        {
            let tokens: Vec<(SeatId, String)> = l
                .seats
                .iter()
                .enumerate()
                .filter(|(_, s)| s.kind == SeatKind::Bot(BotKind::LlmHarness))
                .map(|(i, _)| (SeatId(i as u8), format!("{:032x}", 0xC1A1_0000 + i))) // ≤ MAX_SEATS
                .collect();
            if !tokens.is_empty() {
                out.push(UiAction::ClaimTokens(tokens));
            }
        }
        out
    }

    fn is_admin(&self) -> bool {
        self.room.as_ref().is_some_and(|l| {
            l.seats
                .get(usize::from(l.admin.0))
                .is_some_and(|s| s.owner == Some(self.me))
        })
    }
}

impl RoomService for LoopbackRooms {
    fn create(&mut self, name: &str, mode: MatchMode, transport: RoomTransport) -> Vec<UiAction> {
        if transport == RoomTransport::Relay && !self.relay_up {
            return vec![UiAction::CreateFailed];
        }
        let (code, net) = match transport {
            RoomTransport::Relay => ("ABC234", TransportState::Relay { rtt_ms: 24 }),
            RoomTransport::P2pHost => ("P2PH05", TransportState::P2p { rtt_ms: 38 }),
            RoomTransport::Local => ("LOCAL", TransportState::Local),
        };
        let mut l = self.new_room(code, mode);
        l.seats
            .push(Self::seat(name, SeatKind::Human, 0, Some(self.me)));
        self.hosting_p2p = transport == RoomTransport::P2pHost;
        self.room = Some(l.clone());
        vec![
            UiAction::RoomJoined {
                lobby: Box::new(l),
                seat: Some(SeatId(0)),
            },
            UiAction::Transport(net),
        ]
    }

    fn join(&mut self, code: &RoomCode, name: &str) -> Vec<UiAction> {
        match code.0.as_str() {
            "234567" => {
                let mut l = self.new_room("234567", MatchMode::Duel);
                let mut host = Self::seat("Host", SeatKind::Human, 0, Some(ConnId(0)));
                host.ready = true;
                l.seats.push(host);
                l.seats
                    .push(Self::seat(name, SeatKind::Human, 1, Some(self.me)));
                self.room = Some(l.clone());
                vec![
                    UiAction::RoomJoined {
                        lobby: Box::new(l),
                        seat: Some(SeatId(1)),
                    },
                    UiAction::Transport(TransportState::Relay { rtt_ms: 24 }),
                ]
            }
            "FFFFFF" => vec![UiAction::JoinFailed(proto::ErrorCode::RoomFull)],
            "PPPPPP" => vec![UiAction::JoinFailed(proto::ErrorCode::InProgress)],
            _ => vec![UiAction::JoinFailed(proto::ErrorCode::RoomNotFound)],
        }
    }

    fn lobby(&mut self, op: &LobbyOp) -> Vec<UiAction> {
        let admin = self.is_admin();
        let me = self.me;
        let Some(l) = &mut self.room else {
            return Vec::new();
        };
        let owns = |l: &LobbyState, s: SeatId| {
            l.seats
                .get(usize::from(s.0))
                .is_some_and(|x| x.owner == Some(me))
        };
        let full = l.seats.len() >= usize::from(proto::MAX_SEATS);
        let n = l.seats.len() as u8;
        match op {
            LobbyOp::SetReady(r) => {
                for s in l
                    .seats
                    .iter_mut()
                    .filter(|s| s.owner == Some(me) && s.kind == SeatKind::Human)
                {
                    s.ready = *r;
                }
            }
            LobbyOp::SetName(_) | LobbyOp::BlobOk(_) | LobbyOp::BlobBad(_) => {}
            LobbyOp::SetSpellbook { seat, spellbook } if owns(l, *seat) => {
                l.seats[usize::from(seat.0)].spellbook = Some(spellbook.clone());
            }
            LobbyOp::SetSkin {
                seat,
                skin,
                tombstone,
            } if owns(l, *seat) => {
                let s = &mut l.seats[usize::from(seat.0)];
                s.skin = *skin;
                s.tombstone = *tombstone;
            }
            LobbyOp::SetTeam { seat, team } if admin => {
                if let Some(s) = l.seats.get_mut(usize::from(seat.0)) {
                    s.team = *team;
                }
            }
            LobbyOp::AddBot(kind) if admin && !full => {
                let name = match kind {
                    BotKind::Easy => "Easy Bot",
                    BotKind::Tactical => "Tactical Bot",
                    BotKind::LlmHarness => "LLM Harness Slot",
                };
                let owner = (*kind != BotKind::LlmHarness).then_some(me);
                l.seats
                    .push(Self::seat(name, SeatKind::Bot(*kind), n, owner));
            }
            LobbyOp::AddLocalSeat if !full => {
                l.seats.push(Self::seat(
                    &format!("Player {}", n + 1),
                    SeatKind::Human,
                    n,
                    Some(me),
                ));
            }
            LobbyOp::Kick(seat) if (admin || owns(l, *seat)) && *seat != l.admin => {
                if usize::from(seat.0) < l.seats.len() {
                    l.seats.remove(usize::from(seat.0));
                }
            }
            LobbyOp::SetConfig(c) if admin => {
                if !proto::calamity_offered(
                    c.sudden_death.calamity,
                    proto::ALCHEMICAL_STORM_OFFERED,
                ) {
                    return vec![UiAction::JoinFailed(proto::ErrorCode::Malformed)];
                }
                l.config = c.clone();
            }
            LobbyOp::SetLlmThink(s) if admin && !l.started => {
                l.llm_think_s = (*s).clamp(proto::MIN_LLM_THINK_S, 600);
            }
            LobbyOp::SetLevel(h) if admin => {
                l.level = Some(*h);
                for s in &mut l.seats {
                    s.level_ack = LevelAck::Pending;
                }
                self.ack_wait = 2;
            }
            LobbyOp::Start if admin => {
                let ok = l.seats.len() >= 2
                    && l.level.is_some()
                    && l.seats
                        .iter()
                        .all(|s| s.ready && s.level_ack == LevelAck::Ok);
                if !ok {
                    return vec![UiAction::JoinFailed(proto::ErrorCode::CannotStart)];
                }
                l.started = true;
            }
            LobbyOp::AddBot(_) | LobbyOp::AddLocalSeat => {
                return vec![UiAction::JoinFailed(proto::ErrorCode::RoomFull)];
            }
            _ => return vec![UiAction::JoinFailed(proto::ErrorCode::NotAdmin)],
        }
        self.changed()
    }

    fn leave(&mut self) {
        self.room = None;
        self.hosting_p2p = false;
        self.ack_wait = 0;
        self.guest_wait = 0;
        self.guest_name = None;
    }

    fn p2p(&mut self, op: &P2pOp) -> Vec<UiAction> {
        let fail = |e| vec![UiAction::P2p(P2pEvent::Failed(e))];
        match op {
            P2pOp::GenerateInvite => {
                if !self.hosting_p2p {
                    return fail(P2pError::IceFailed);
                }
                self.invites += 1;
                vec![UiAction::P2p(P2pEvent::Invite(format!(
                    "arp1-invite-{}",
                    self.invites
                )))]
            }
            P2pOp::AcceptAnswer(a) => {
                if a == "arp1-answer-ice" {
                    return fail(P2pError::IceFailed);
                }
                if !a.starts_with("arp1-answer-") {
                    return fail(P2pError::InvalidAnswer);
                }
                let Some(l) = &mut self.room else {
                    return Vec::new();
                };
                if l.seats.len() < usize::from(proto::MAX_SEATS) {
                    let n = l.seats.len() as u8;
                    let mut guest = Self::seat(
                        &format!("Guest {n}"),
                        SeatKind::Human,
                        n,
                        Some(ConnId(10 + u16::from(n))),
                    );
                    guest.ready = true;
                    l.seats.push(guest);
                }
                self.changed()
            }
            P2pOp::GenerateAnswer { invite, name } => {
                if !invite.starts_with("arp1-invite-") {
                    return fail(P2pError::InvalidInvite);
                }
                self.guest_wait = 3;
                let trimmed = name.trim();
                self.guest_name = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                vec![UiAction::P2p(P2pEvent::Answer("arp1-answer-1".into()))]
            }
            P2pOp::Abort => {
                self.guest_wait = 0;
                self.guest_name = None;
                Vec::new()
            }
        }
    }

    fn tick(&mut self) -> Vec<UiAction> {
        let mut out = Vec::new();
        if self.ack_wait > 0 {
            self.ack_wait -= 1;
            if self.ack_wait == 0 {
                if let Some(l) = &mut self.room {
                    for s in &mut l.seats {
                        s.level_ack = LevelAck::Ok;
                    }
                }
                out.extend(self.changed());
            }
        }
        if self.guest_wait > 0 {
            self.guest_wait -= 1;
            if self.guest_wait == 0 {
                let mut l = self.new_room("P2PH05", MatchMode::Duel);
                let mut host = Self::seat("P2P Host", SeatKind::Human, 0, Some(ConnId(0)));
                host.ready = true;
                l.seats.push(host);
                let guest_name = self.guest_name.take().unwrap_or_else(|| "Guest".to_owned());
                l.seats
                    .push(Self::seat(&guest_name, SeatKind::Human, 1, Some(self.me)));
                self.room = Some(l.clone());
                out.push(UiAction::RoomJoined {
                    lobby: Box::new(l),
                    seat: Some(SeatId(1)),
                });
                out.push(UiAction::Transport(TransportState::P2p { rtt_ms: 38 }));
            }
        }
        out
    }

    fn state(&self) -> Option<&LobbyState> {
        self.room.as_ref()
    }

    fn busy(&self) -> bool {
        self.ack_wait > 0 || self.guest_wait > 0
    }

    fn match_ended(&mut self) {
        if let Some(l) = &mut self.room {
            l.started = false;
            for s in l.seats.iter_mut().filter(|s| s.kind == SeatKind::Human) {
                s.ready = false;
            }
        }
    }
}

/// Scripted turn machine and read-outs (see the module docs). Phase lengths follow the tech §3.5
/// defaults (chaos fixed at 2 s); scripted opponents cast after half a second of `Action`.
#[derive(Clone, Debug, Default)]
pub struct ScriptedSim {
    running: bool,
    sandbox: bool,
    local: Option<SeatId>,
    teams: Vec<TeamId>,
    names: Vec<String>,
    facts: HudFacts,
    /// Ticks spent in the current phase.
    in_phase: u32,
    sub_ms: u32,
    physics_ticks: Option<u32>,
    testbox_shots: u32,
    damage: Vec<u32>,
    /// Per-seat spell cooldowns; `facts.spell_cooldowns` shows the local seat's (or active seat's
    /// for spectators).
    cooldowns: Vec<[u8; sim::SLOTS]>,
    total_ticks: u32,
    cast_log: Vec<CastLogEntry>,
    saved_replay: Option<ReplayFacts>,
    replay_active: Option<ReplayFacts>,
    replay_quarters: u32,
    replay_file: Option<ReplayFacts>,
}

fn phase_len(p: TurnPhase) -> Option<u32> {
    match p {
        TurnPhase::TurnIntro => Some(60),
        TurnPhase::Action => Some(1200),
        TurnPhase::Retreat => Some(180),
        TurnPhase::Chaos => Some(120),
        TurnPhase::TurnResolve => Some(60),
        TurnPhase::Sandbox => None,
    }
}

impl ScriptedSim {
    fn sync_dock_cooldowns(&mut self) {
        let dock_seat = usize::from(self.local.or(self.facts.active_seat).map_or(0, |s| s.0));
        if let Some(cds) = self.cooldowns.get(dock_seat) {
            self.facts.spell_cooldowns = *cds;
        }
    }

    fn enter(&mut self, p: TurnPhase) {
        self.facts.phase = Some(p);
        self.in_phase = 0;
        self.facts.ticks_left = phase_len(p);
        if p == TurnPhase::TurnIntro {
            let wz = self.facts.active_artificer.map_or(0, |w| w.0);
            if let Some(w) = self.facts.artificers.iter_mut().find(|w| w.id.0 == wz) {
                w.hover = 100;
            }
            let seat = usize::from(self.facts.active_seat.map_or(0, |s| s.0));
            if let Some(cds) = self.cooldowns.get_mut(seat) {
                for c in cds.iter_mut() {
                    *c = c.saturating_sub(1);
                }
            }
            self.sync_dock_cooldowns();
            if self.local.is_none() || self.facts.active_seat == self.local {
                self.facts.swift_cooldown = self.facts.swift_cooldown.saturating_sub(1);
            }
            self.facts.swift_used = false;
        }
    }

    fn next_turn(&mut self) {
        let n = self.facts.artificers.len().max(1) as u8;
        let next = self.facts.active_seat.map_or(0, |s| (s.0 + 1) % n);
        self.facts.turn += 1;
        if next == 0 {
            self.facts.round += 1;
        }
        self.facts.active_seat = Some(SeatId(next));
        self.facts.active_artificer = Some(ArtificerId(next));
        for w in &mut self.facts.artificers {
            w.is_active = w.id.0 == next;
        }
        self.facts.wind_pct = ((self.facts.turn * 37 % 200) as i32 - 100) as i8;
        self.enter(TurnPhase::TurnIntro);
    }

    fn step(&mut self) {
        let Some(p) = self.facts.phase else { return };
        self.total_ticks = self.total_ticks.saturating_add(1);
        self.in_phase += 1;
        if let Some(len) = phase_len(p) {
            self.facts.ticks_left = Some(len.saturating_sub(self.in_phase));
        }
        if let Some(l) = &mut self.facts.live
            && let Some(ticks) = l.sudden_death_in
        {
            l.sudden_death = ticks == 0;
            l.sudden_death_in = ticks.checked_sub(1);
        }
        let local_turn = self.facts.active_seat == self.local;
        match p {
            TurnPhase::Action if !local_turn && self.in_phase >= 30 => self.cast(0),
            TurnPhase::Action if self.in_phase >= 1200 => self.enter(TurnPhase::Retreat),
            TurnPhase::TurnIntro if self.in_phase >= 60 => self.enter(TurnPhase::Action),
            TurnPhase::Retreat if self.in_phase >= 180 => self.enter(TurnPhase::Chaos),
            TurnPhase::Chaos if self.in_phase >= 120 => self.enter(TurnPhase::TurnResolve),
            TurnPhase::TurnResolve if self.in_phase >= 60 => self.next_turn(),
            _ => {}
        }
    }

    fn cast(&mut self, wand: u8) {
        let seat = self.facts.active_seat.map_or(0, |s| s.0);
        if let Some(target) = self.facts.artificers.iter_mut().find(|w| w.id.0 != seat) {
            target.hp = target.hp.saturating_sub(12);
            if let Some(d) = self.damage.get_mut(usize::from(seat)) {
                *d += 12;
            }
        }
        // Scripted: 2 turns, ticking down at the caster's own intro (so `1 turn` next turn).
        if let Some(cds) = self.cooldowns.get_mut(usize::from(seat))
            && let Some(c) = cds.get_mut(usize::from(wand))
        {
            *c = 2;
        }
        self.sync_dock_cooldowns();
        let caster = self
            .names
            .get(usize::from(seat))
            .cloned()
            .unwrap_or_else(|| format!("Artificer {}", u16::from(seat) + 1));

        crate::model::push_bounded_cast_log(
            &mut self.cast_log,
            CastLogEntry {
                tick: self.total_ticks,
                round: self.facts.round.max(1),
                turn: self.facts.turn,
                seat: SeatId(seat),
                caster,
                slot: wand,
                spell_name: format!("Spell {}", u16::from(wand) + 1),
                rune_chain: "Spark Bolt".into(),
                damage: 12,
                self_damage: 0,
                indirect: Some(Default::default()),
                chain: 1,
                knockouts: 0,
                is_archived: false,
                stolen_from: Vec::new(),
                is_ultimate: false, // The scripted service always casts one unmodified spark bolt.
                is_local: self.local == Some(SeatId(seat)),
                crushed_self: 0,
            },
        );
        self.enter(TurnPhase::Retreat);
    }
}

impl SimService for ScriptedSim {
    fn start_match(&mut self, lobby: &LobbyState, local: Option<SeatId>) {
        *self = ScriptedSim {
            physics_ticks: self.physics_ticks,
            saved_replay: self.saved_replay.clone(),
            ..ScriptedSim::default()
        };
        self.running = true;
        self.local = local;
        self.teams = lobby.seats.iter().map(|s| s.team).collect();
        self.names = lobby.seats.iter().map(|s| s.name.clone()).collect();
        self.damage = vec![0; lobby.seats.len()];
        self.cooldowns = vec![[0; sim::SLOTS]; lobby.seats.len()];
        self.facts = HudFacts {
            round: 1,
            wind_pct: 35,
            active_seat: Some(SeatId(0)),
            active_artificer: Some(ArtificerId(0)),
            artificers: lobby
                .seats
                .iter()
                .enumerate()
                .map(|(i, s)| HudArtificer {
                    id: ArtificerId(i as u8),
                    team: s.team,
                    hp: lobby.config.hp,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: s.name.clone(),
                    seat: Some(SeatId(i as u8)),
                    is_local: local == Some(SeatId(i as u8)),
                    is_active: i == 0,
                    lives: None,
                    down: false,
                    leads: false,
                })
                .collect(),
            ..HudFacts::default()
        };
        if lobby.config.mode == sim::MatchMode::Live {
            // Live Trial: everyone acts at once, so the local seat is the active one. Lives and
            // the Sudden Death clock replace turns.
            let me = local.unwrap_or(SeatId(0));
            self.facts.active_seat = Some(me);
            self.facts.active_artificer = Some(ArtificerId(me.0));
            for w in &mut self.facts.artificers {
                w.lives = Some(sim::LIVE_TRIAL_LIVES);
                w.is_active = w.seat == Some(me);
            }
            self.facts.live = Some(crate::HudLive {
                lives: sim::LIVE_TRIAL_LIVES,
                sudden_death_in: Some(90 * sim::TICKS_PER_SECOND),
                ..crate::HudLive::default()
            });
            self.enter(TurnPhase::Sandbox);
            return;
        }
        self.enter(TurnPhase::TurnIntro);
    }

    fn start_sandbox(&mut self) {
        *self = ScriptedSim::default();
        self.running = true;
        self.sandbox = true;
        self.local = Some(SeatId(0));
        self.facts = HudFacts {
            phase: Some(TurnPhase::Sandbox),
            round: 1,
            active_seat: Some(SeatId(0)),
            active_artificer: Some(ArtificerId(0)),
            artificers: vec![HudArtificer {
                id: ArtificerId(0),
                team: TeamId(0),
                hp: 120,
                hover: 100,
                stain: None,
                danger: false,
                name: "Sandbox".into(),
                seat: Some(SeatId(0)),
                is_local: true,
                is_active: true,
                lives: None,
                down: false,
                leads: false,
            }],
            ..HudFacts::default()
        };
    }

    fn sandbox_op(&mut self, op: crate::SandboxOp) {
        match op {
            crate::SandboxOp::WalkDummies(on) => self.facts.walking_dummies = on,
            crate::SandboxOp::Reset => self.facts.walking_dummies = false,
            _ => {}
        }
    }

    fn act(&mut self, act: Act) {
        if !self.running {
            return;
        }
        let action = matches!(
            self.facts.phase,
            Some(TurnPhase::Action | TurnPhase::Sandbox)
        );
        match act {
            Act::Swift { .. } if action && !self.facts.swift_used => {
                self.facts.swift_used = !self.sandbox;
            }
            Act::Cast { slot, .. } if action => {
                if self.sandbox {
                    self.facts.callout = Some("ALCHEMICAL MASTERPIECE!".into());
                } else {
                    self.cast(slot);
                }
            }
            Act::EndTurn if self.facts.phase == Some(TurnPhase::Action) => {
                self.enter(TurnPhase::Retreat)
            }
            _ => {}
        }
    }

    fn concede(&mut self) -> Vec<UiAction> {
        if !self.running {
            return Vec::new();
        }
        self.running = false;
        let loser = self
            .local
            .and_then(|s| self.teams.get(usize::from(s.0)).copied());
        let winner = self.teams.iter().copied().find(|t| Some(*t) != loser);
        let rows = self
            .names
            .iter()
            .zip(&self.teams)
            .enumerate()
            .map(|(i, (n, team))| PostMatchRow {
                name: n.clone(),
                team: *team,
                survived_ticks: self.facts.turn * 600,
                damage_dealt: self.damage.get(i).copied().unwrap_or(0),
                env_damage: 0,
                self_damage: 0,
                kos: 0,
                stolen: 0,
            })
            .collect();
        let total_ticks = self.total_ticks.max(600);
        let cast_log = self.cast_log.clone();
        self.saved_replay = Some(ReplayFacts {
            map_title: "Starter Arena".into(),
            current_tick: 0,
            total_ticks,
            current_turn: 0,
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
            builds: "Artificer · Codex 1\n1  Spark Bolt".into(),
            local_only: false,
            indirect_damage: 0,
            knockout_without_line: false,
            moment_ticks: cast_log.iter().map(|c| c.tick).collect(),
            cast_log: cast_log.clone(),
        });
        vec![UiAction::MatchOver(Box::new(PostMatchFacts {
            gave_up: false,
            why: None,
            outcome: Some(winner.map_or(Outcome::Draw, Outcome::Win)),
            rows,
            highlight: Some("Graceful Exit: conceded with dignity".into()),
            cast_log,
            has_replay: true,
            knockout_without_line: false,
        }))]
    }

    fn testbox(&mut self, op: &TestboxOp) -> Vec<UiAction> {
        let value = match op {
            TestboxOp::Fire { slot, x, y, .. } => {
                self.testbox_shots += 1;
                let h = sim::rng::rng(
                    u64::from(*slot),
                    self.testbox_shots,
                    (*x).clamp(0, 0xFFFF) as u16,
                    (*y).clamp(0, 0xFFFF) as u16,
                    0,
                );
                format!("shots {} · state {h:08x}", self.testbox_shots)
            }
            TestboxOp::Retry => {
                self.testbox_shots = 1;
                "shots 1 · fresh ground".to_owned()
            }
            TestboxOp::Reset | TestboxOp::Adopt => {
                self.testbox_shots = 0;
                "reset".into()
            }
        };
        vec![UiAction::CanvasReadout {
            id: ids::CANVAS_CRAFT_TESTBOX.id(),
            value,
        }]
    }

    fn level_physics(&mut self, running: bool) {
        self.physics_ticks = running.then_some(self.physics_ticks.unwrap_or(0));
    }

    fn stop(&mut self) {
        *self = ScriptedSim {
            physics_ticks: self.physics_ticks,
            saved_replay: self.saved_replay.clone(),
            replay_active: self.replay_active.clone(),
            ..ScriptedSim::default()
        };
    }

    fn tick(&mut self, dt_ms: u32) -> Vec<UiAction> {
        let total = self.sub_ms + dt_ms.min(60_000) * sim::TICKS_PER_SECOND;
        let ticks = total / 1000;
        self.sub_ms = total % 1000;
        let mut out = Vec::new();
        if let Some(t) = &mut self.physics_ticks {
            *t += ticks;
            if ticks > 0 {
                out.push(UiAction::CanvasReadout {
                    id: ids::CANVAS_CANVAS_LEVEL.id(),
                    value: format!("physics ticks {t}"),
                });
            }
        }
        if self.running {
            for _ in 0..ticks.min(3600) {
                self.step();
            }
            out.push(UiAction::HudFacts(Box::new(self.facts.clone())));
        } else if let Some(r) = &mut self.replay_active
            && !r.paused
            && !r.finished
            && ticks > 0
        {
            let quarter_ticks = self.replay_quarters
                + ticks
                    * match r.speed {
                        ReplaySpeed::Quarter => 1,
                        ReplaySpeed::Half => 2,
                        ReplaySpeed::Normal => 4,
                        ReplaySpeed::Double => 8,
                        ReplaySpeed::Quad => 16,
                    };
            let step = quarter_ticks / 4;
            self.replay_quarters = quarter_ticks % 4;
            r.current_tick = r.current_tick.saturating_add(step).min(r.total_ticks);
            r.current_turn = r.current_tick / 180;
            r.current_round = ((r.current_turn / 2) + 1).min(u32::from(u16::MAX)) as u16;
            r.finished = r.total_ticks > 0 && r.current_tick >= r.total_ticks;
            out.push(UiAction::ReplayFacts(Box::new(r.clone())));
        }
        out
    }

    fn replay(&mut self, op: &ReplayOp) -> Vec<UiAction> {
        match op {
            ReplayOp::OpenLatest => {
                let base = self.saved_replay.clone().unwrap_or_else(|| ReplayFacts {
                    map_title: "Starter Arena".into(),
                    current_tick: 0,
                    total_ticks: 600,
                    current_turn: 0,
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
                    builds: "Artificer · Codex 1\n1  Spark Bolt".into(),
                    local_only: false,
                    indirect_damage: 0,
                    knockout_without_line: false,
                    moment_ticks: vec![60, 300],
                    cast_log: Vec::new(),
                });
                self.replay_active = Some(base.clone());
                vec![UiAction::ReplayFacts(Box::new(base))]
            }
            ReplayOp::ImportCode(code) => {
                let trimmed = code.trim();
                if trimmed.eq_ignore_ascii_case("arrp1.stub") {
                    let base = self.saved_replay.clone().unwrap_or_else(|| ReplayFacts {
                        map_title: "Imported Replay".into(),
                        current_tick: 0,
                        total_ticks: 600,
                        current_turn: 0,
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
                        builds: "Artificer · Codex 1\n1  Spark Bolt".into(),
                        local_only: false,
                        indirect_damage: 0,
                        knockout_without_line: false,
                        moment_ticks: vec![60, 300],
                        cast_log: Vec::new(),
                    });
                    self.replay_active = Some(base.clone());
                    vec![UiAction::ReplayFacts(Box::new(base))]
                } else {
                    vec![UiAction::ReplayImportFailed(
                        "Not a valid replay code (expected arrp1.… container)".into(),
                    )]
                }
            }
            ReplayOp::ChooseFile => {
                if let Some(record) = self.replay_file.clone() {
                    self.replay_active = Some(record.clone());
                    vec![UiAction::ReplayFacts(Box::new(record))]
                } else {
                    vec![UiAction::ReplayImportFailed(
                        "No local replay selected.".into(),
                    )]
                }
            }
            ReplayOp::DownloadFile => {
                self.replay_file = self
                    .saved_replay
                    .clone()
                    .or_else(|| self.replay_active.clone());
                vec![UiAction::ReplayDownloadStarted]
            }
            ReplayOp::ExportLatest => vec![UiAction::ReplayExported("arrp1.stub".into())],
            ReplayOp::SetPaused(p) => {
                if let Some(r) = &mut self.replay_active {
                    r.paused = *p;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::SetSpeed(s) => {
                if let Some(r) = &mut self.replay_active {
                    r.speed = *s;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::SeekTick(t) => {
                if let Some(r) = &mut self.replay_active {
                    r.current_tick = (*t).min(r.total_ticks);
                    r.current_turn = r.current_tick / 180;
                    r.current_round = ((r.current_turn / 2) + 1).min(u32::from(u16::MAX)) as u16;
                    r.finished = r.total_ticks > 0 && r.current_tick >= r.total_ticks;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::StepTurn(dir) => {
                if let Some(r) = &mut self.replay_active {
                    let next = if *dir >= 0 {
                        r.current_tick.saturating_add(180).min(r.total_ticks)
                    } else {
                        r.current_tick.saturating_sub(180)
                    };
                    r.current_tick = next;
                    r.current_turn = r.current_tick / 180;
                    r.current_round = ((r.current_turn / 2) + 1).min(u32::from(u16::MAX)) as u16;
                    r.finished = r.total_ticks > 0 && r.current_tick >= r.total_ticks;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::NextMoment => {
                if let Some(r) = &mut self.replay_active {
                    let t = r
                        .moment_ticks
                        .iter()
                        .find(|&&t| t > r.current_tick)
                        .or_else(|| r.moment_ticks.first())
                        .copied()
                        .unwrap_or(r.total_ticks);
                    r.current_tick = t.saturating_sub(120);
                    r.finished = false;
                    r.paused = false;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::Restart => {
                if let Some(r) = &mut self.replay_active {
                    r.current_tick = 0;
                    r.current_turn = 0;
                    r.current_round = 1;
                    r.finished = false;
                    return vec![UiAction::ReplayFacts(Box::new(r.clone()))];
                }
                Vec::new()
            }
            ReplayOp::Exit => {
                self.replay_active = None;
                Vec::new()
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The shell

/// Model + services. `Clone` (with clonable services) so the crawler can explore from a state.
#[derive(Clone, Debug)]
pub struct HeadlessShell<R = LoopbackRooms, S = MemStorage, M = ScriptedSim, P = LoopbackParty> {
    pub model: UiModel,
    pub rooms: R,
    pub storage: S,
    pub sim: M,
    pub party: P,
    /// Every effect the model emitted, in order (for tests).
    pub effects: Vec<UiEffect>,
    pub clipboard: Option<String>,
    /// When `true`, an external shell (the browser) executes `PasteFromClipboard` asynchronously
    /// instead of reading `self.clipboard` synchronously.
    pub external_clipboard: bool,
}

impl HeadlessShell {
    /// The stub catalog and stub services, booted. It offers hosting without a server, which the game keeps hidden
    /// ([`crate::model::P2P_HOST_OFFERED`]), so that the suites still walk through it.
    pub fn stub() -> HeadlessShell {
        let mut s = HeadlessShell::with_catalog(Arc::new(Catalog::stub()));
        s.model.offer_p2p_host(true);
        s
    }

    pub fn with_catalog(cat: Arc<Catalog>) -> HeadlessShell {
        let level = cat
            .arenas
            .first()
            .map_or(sim::BlobHash(0), |(_, d)| sim::BlobHash::of(&d.to_bytes()));
        let mut s = HeadlessShell {
            model: UiModel::new(cat, 1234),
            rooms: LoopbackRooms::new(level),
            storage: MemStorage::default(),
            sim: ScriptedSim::default(),
            party: LoopbackParty::default(),
            effects: Vec::new(),
            clipboard: None,
            external_clipboard: false,
        };
        s.boot();
        s
    }

    /// A fresh model over the same storage, as after a page reload (UI-9).
    pub fn reload(&self) -> HeadlessShell {
        let mut rooms = LoopbackRooms::new(self.rooms.level);
        rooms.relay_up = self.rooms.relay_up;
        let mut s = HeadlessShell {
            model: UiModel::new(Arc::new(self.model.catalog().clone()), 1234),
            rooms,
            storage: self.storage.clone(),
            sim: ScriptedSim::default(),
            party: LoopbackParty::default(),
            effects: Vec::new(),
            clipboard: None,
            external_clipboard: self.external_clipboard,
        };
        s.model.offer_p2p_host(self.model.offers_p2p_host);
        s.boot();
        s
    }
}

impl<R: RoomService, S: Storage, M: SimService, P: PartyService> HeadlessShell<R, S, M, P> {
    /// Runs the model's startup loads.
    pub fn boot(&mut self) {
        let mut q = VecDeque::new();
        for e in self.model.boot() {
            self.run(e, &mut q);
        }
        self.drain(q);
    }

    pub fn snapshot(&self) -> UiSnapshot {
        self.model.view()
    }

    /// Shared snapshot for the current model generation (cheap to clone).
    pub fn snapshot_arc(&self) -> Arc<UiSnapshot> {
        self.model.view_arc()
    }

    /// See [`UiModel::set_layout`]. A shell setter, not a `UiAction`, so crawlers never toggle it.
    pub fn set_layout(&mut self, layout: crate::LayoutMode) {
        self.model.set_layout(layout);
    }

    /// See [`UiModel::held`].
    pub fn held(&self) -> u8 {
        self.model.held()
    }

    /// Applies one action and everything it cascades into.
    pub fn act(&mut self, action: UiAction) {
        let mut q = VecDeque::new();
        q.push_back(action);
        self.drain(q);
    }

    /// Time passes: model timers and service progress.
    pub fn tick(&mut self, dt_ms: u32) {
        let mut q = VecDeque::new();
        // Process party changes before evaluating a follow countdown.
        // A frozen tab may have been kicked while its UI was asleep.
        q.extend(self.party.tick());
        q.push_back(UiAction::Tick { dt_ms });
        q.extend(self.rooms.tick());
        q.extend(self.sim.tick(dt_ms));
        self.drain(q);
    }

    /// Nothing outstanding in the model or the services.
    pub fn settled(&self) -> bool {
        self.model.view().settled && !self.rooms.busy() && !self.party.busy()
    }

    fn drain(&mut self, mut q: VecDeque<UiAction>) {
        let mut n = 0;
        while let Some(a) = q.pop_front() {
            n += 1;
            if n > MAX_CASCADE {
                break;
            }
            let was_match = matches!(self.model.screen(), Screen::Match { sandbox: false });
            for e in self.model.update(a) {
                self.run(e, &mut q);
            }
            // A room that just started its match starts the sim.
            let is_match = matches!(self.model.screen(), Screen::Match { sandbox: false });
            if is_match
                && !was_match
                && let Some(l) = self.rooms.state().filter(|l| l.started)
            {
                let local = self.model.room().and_then(|r| r.seat);
                self.sim.start_match(l, local);
                q.extend(self.sim.tick(0));
            }
        }
    }

    fn run(&mut self, e: UiEffect, q: &mut VecDeque<UiAction>) {
        // Replay imports may be several MiB and contain player artwork.
        // The service consumes them immediately. No copy belongs in effect history.
        if !matches!(e, UiEffect::Replay(ReplayOp::ImportCode(_))) {
            self.effects.push(e.clone());
        }
        match e {
            UiEffect::CreateRoom {
                name,
                mode,
                transport,
            } => q.extend(self.rooms.create(&name, mode, transport)),
            UiEffect::WatchRoom { code, name } => q.extend(self.rooms.watch(&code, &name)),
            UiEffect::JoinRoom { code, name } => q.extend(self.rooms.join(&code, &name)),
            UiEffect::Lobby(op) => {
                if let LobbyOp::SetLevel(doc_hash) = &op
                    && let Some(doc) = self.model.level_doc_by_hash(*doc_hash)
                    && let Some(blob) = doc.to_level_blob()
                {
                    self.rooms.register_level(*doc_hash, blob);
                }
                q.extend(self.rooms.lobby(&op));
            }
            UiEffect::LeaveRoom => {
                self.rooms.leave();
                self.sim.stop();
            }
            UiEffect::P2p(op) => q.extend(self.rooms.p2p(&op)),
            UiEffect::Concede => {
                self.rooms.match_ended();
                q.extend(self.sim.concede());
                if let Some(l) = self.rooms.state() {
                    q.push_back(UiAction::LobbyChanged(Box::new(l.clone())));
                }
            }
            UiEffect::MatchAct { act, .. } => {
                self.sim.act(act);
                q.extend(self.sim.tick(0));
            }
            UiEffect::StartLocal { start, blobs, name } => {
                self.sim.start_sandbox_local(&start, &blobs, &name);
                q.extend(self.sim.tick(0));
            }
            UiEffect::Sandbox(op) => {
                self.sim.sandbox_op(op);
                q.extend(self.sim.tick(0));
            }
            UiEffect::Painted { canvas, cells } => {
                if canvas == ids::CANVAS_HUD_WORLD.id() {
                    self.sim.paint_world(&cells);
                }
            }
            UiEffect::Testbox(op) => q.extend(self.sim.testbox(&op)),
            UiEffect::LevelPhysics { running } => self.sim.level_physics(running),
            UiEffect::Profile(op) => q.extend(self.storage.profile(op)),
            UiEffect::Storage(op) => match op {
                StorageOp::Save { key, bytes } => {
                    self.storage.save(&key, &bytes);
                    q.push_back(UiAction::Saved { key });
                }
                StorageOp::Load { key } => {
                    let bytes = self.storage.load(&key);
                    q.push_back(UiAction::Loaded { key, bytes });
                }
                StorageOp::Delete { key } => self.storage.delete(&key),
            },
            UiEffect::CopyToClipboard(s) => self.clipboard = Some(s),
            UiEffect::PasteFromClipboard(id) => {
                if !self.external_clipboard {
                    if let Some(text) = self.clipboard.clone() {
                        q.push_back(UiAction::Type { id, text });
                    } else {
                        q.push_back(UiAction::ClipboardFailed);
                    }
                }
            }
            UiEffect::Sfx(_)
            | UiEffect::ApplySettings
            | UiEffect::OpenFeedback
            | UiEffect::ReloadPage
            | UiEffect::ReturnToSeat => {}
            UiEffect::Party(op) => q.extend(self.party.op(&op)),
            UiEffect::Replay(op) => q.extend(self.sim.replay(&op)),
        }
    }
}

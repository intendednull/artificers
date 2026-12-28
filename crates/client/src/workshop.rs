//! The Lab and Practice are separate open rooms. The party stores a pointer
//! to each, never a game seat token. A submitted pointer is provisional until
//! the server publishes it in the current membership's authoritative State.
use crate::hub_session::{HubConfig, HubEvent, HubLoadout, HubSession};
use crate::party::{self, WorkshopTicket};
use crate::relay_link::Endpoint;
#[cfg(any(not(test), target_arch = "wasm32"))]
use crate::relay_link::HttpEndpoint;
#[cfg(all(test, not(target_arch = "wasm32")))]
use coordinator_tests::Allocator as HttpEndpoint;
use net::Failure;
use proto::{ActivityKind, ErrorCode, RoomCode};
use sim::{SeatId, Sim, SimEvent, TickInput, TurnView};

const HIDDEN_LEAVE_MS: u64 = 30_000;
const ANNOUNCE_TIMEOUT_MS: u64 = 12_000;

/// An offer is single use. Even if the acknowledgement is delayed, no
/// second copy can cross a kick and restore an abandoned room code.
#[derive(Default)]
struct Offer(Option<u64>);

impl Offer {
    fn pending(&mut self, now: u64, send: impl FnOnce() -> bool) -> bool {
        if let Some(until) = self.0 {
            return now < until;
        }
        self.0 = Some(now.saturating_add(ANNOUNCE_TIMEOUT_MS));
        send()
    }
}

const REOPEN_MS: u64 = 12_000;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum State {
    #[default]
    Solo,
    Joining,
    Seated,
    Watching,
    Crafting,
    Failed,
    Reload,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Solo => "",
            Self::Joining => "Joining party…",
            Self::Seated => "Together",
            Self::Watching => "Watching · waiting for a seat",
            Self::Crafting => "Crafting",
            Self::Failed => "Local only · retrying",
            Self::Reload if cfg!(target_arch = "wasm32") => "Reload to share the Lab",
            Self::Reload => "Update to share the Lab",
        }
    }
}

enum Route {
    Allocating(HttpEndpoint),
    /// Creation is local to this tab until the party confirms a winner.
    Offering {
        room: RoomCode,
        offer: Offer,
    },
    Following,
    Unavailable {
        retry_at: Option<u64>,
    },
}

/// Driven on the client thread, like the ordinary room transports.
#[derive(Default)]
pub(crate) struct Workshop {
    link: Option<Link>,
    hidden_since: Option<u64>,
}

struct Link {
    ticket: WorkshopTicket,
    route: Route,
    config: HubConfig,
    world: Option<Box<HubSession>>,
    crafting: bool,
    snapshots: u32,
    full: bool,
    generation: u64,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close_world();
    }
}

impl Link {
    fn new(ticket: WorkshopTicket, config: HubConfig, now: u64) -> Self {
        let mut link = Self {
            ticket,
            config,
            route: Route::Following,
            world: None,
            crafting: false,
            snapshots: 0,
            full: false,
            generation: crate::play::next_generation(),
        };
        link.connect(now);
        link
    }

    fn close_world(&mut self) {
        if let Some(mut session) = self.world.take() {
            session.leave();
        }
    }

    fn unavailable(&mut self, now: u64, reload: bool) {
        self.close_world();
        self.route = Route::Unavailable {
            retry_at: (!reload).then(|| now.saturating_add(REOPEN_MS)),
        };
    }

    fn connect(&mut self, now: u64) {
        if let Some(room) = self.ticket.slot.clone() {
            self.open(room, false, now);
        } else {
            self.allocate();
        }
    }

    fn allocate(&mut self) {
        self.close_world();
        let mut endpoint = HttpEndpoint::default();
        endpoint.create();
        self.route = Route::Allocating(endpoint);
    }

    fn open(&mut self, room: RoomCode, host: bool, now: u64) {
        self.close_world();
        let target = room.clone();
        let connect = Box::new(move || crate::relay_link::with_endpoint(|e| e.connect(&target.0)));
        let new_session = if host {
            HubSession::create_remote(self.config.clone(), room.clone(), connect)
        } else {
            HubSession::join_remote(self.config.clone(), room.clone(), connect)
        };
        let Ok(mut world) = new_session else {
            self.unavailable(now, true);
            return;
        };
        if self.crafting {
            world.step_out_for_crafting();
        }
        self.world = Some(Box::new(world));
        self.generation = crate::play::next_generation();
        self.snapshots = 0;
        self.full = false;
        self.route = if host {
            Route::Offering {
                room,
                offer: Offer::default(),
            }
        } else {
            Route::Following
        };
    }

    /// A changed canonical slot wins over *any* late allocation or announcement.
    /// Preserve the socket when the winning code is our own.
    fn observe(&mut self, ticket: WorkshopTicket, now: u64) {
        let changed = self.ticket.slot != ticket.slot;
        let renamed = self.config.name != ticket.name;
        self.ticket = ticket;
        if renamed {
            // A room name travels only with Hello. A fresh connection
            // reclaims a free seat without editing the canonical room.
            self.config.name.clone_from(&self.ticket.name);
            self.connect(now);
            return;
        }
        if changed {
            if matches!(&self.route, Route::Offering {room,..} if Some(room) == self.ticket.slot.as_ref())
            {
                self.route = Route::Following;
            } else {
                self.connect(now);
            }
        }
    }

    fn step(&mut self, now: u64, input: Option<TickInput>) {
        match &mut self.route {
            Route::Allocating(endpoint) => {
                match endpoint.poll_create() {
                    Some(Ok(code)) => self.open(RoomCode(code), true, now),
                    Some(Err(_)) => self.unavailable(now, false),
                    None => {}
                }
                return;
            }
            Route::Unavailable { retry_at } => {
                if retry_at.is_some_and(|t| now >= t) {
                    self.connect(now);
                }
                return;
            }
            _ => {}
        }
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let input = input.filter(|_| {
            !self.crafting && matches!(self.route, Route::Following) && world.local_seat().is_some()
        });
        world.step(now, input);
        for event in world.drain_events() {
            match event {
                // Only an explicit not-found response can supersede a party room.
                HubEvent::Failed(Failure::Refused(ErrorCode::RoomNotFound))
                    if matches!(self.route, Route::Following) && self.ticket.slot.is_some() =>
                {
                    self.allocate();
                    return;
                }
                HubEvent::Failed(reason) => {
                    let incompatible = matches!(
                        reason,
                        Failure::Refused(ErrorCode::VersionMismatch) | Failure::Resolve(_)
                    );
                    self.unavailable(now, incompatible);
                    return;
                }
                HubEvent::Desync(_) => {
                    self.unavailable(now, false);
                    return;
                }
                HubEvent::EpochRestarted(_) => {
                    self.generation = crate::play::next_generation();
                    self.full = false;
                }
                HubEvent::SnapshotRestored(_) => {
                    self.snapshots = self.snapshots.saturating_add(1);
                }
                HubEvent::RoomFull => self.full = true,
                _ => {}
            }
        }
        if let Route::Offering { room, offer } = &mut self.route
            && world.is_ready()
            && !offer.pending(now, || self.ticket.announce(room.clone()))
        {
            self.unavailable(now, false);
            return;
        }
        if world.local_seat().is_some() {
            self.full = false;
        }
    }

    fn state(&self) -> State {
        match self.route {
            Route::Unavailable { retry_at: None } => State::Reload,
            Route::Unavailable { .. } => State::Failed,
            Route::Following if self.world.as_ref().is_some_and(|w| w.is_ready()) => {
                if self.crafting {
                    State::Crafting
                } else if self
                    .world
                    .as_ref()
                    .and_then(|w| w.local_artificer_feet())
                    .is_some()
                {
                    State::Seated
                } else if self.full {
                    State::Watching
                } else {
                    State::Joining
                }
            }
            _ => State::Joining,
        }
    }
}

impl Workshop {
    /// A hidden tab may stop receiving render callbacks altogether. The
    /// party worker calls this too, without touching the game transport.
    pub fn visibility(&mut self, hidden: bool, now: u64) {
        if hidden {
            self.hidden_since.get_or_insert(now);
        }
        if let Some(since) = self.hidden_since {
            let keep = now.saturating_sub(since) < HIDDEN_LEAVE_MS
                && self.link.as_ref().is_some_and(|link| {
                    matches!(link.route, Route::Following)
                        && WorkshopTicket::current(link.ticket.kind).is_some_and(|member| {
                            member.same_member(&link.ticket)
                                && member.slot == link.ticket.slot
                                && member.name == link.config.name
                        })
                });
            if !keep {
                self.link = None;
            } else if let Some(world) = self.link.as_mut().and_then(|l| l.world.as_mut()) {
                world.set_tab_hidden(hidden);
                if hidden {
                    // Keep pings and deterministic checkpoint votes flowing
                    // during the seat grace. A hidden session emits no inputs.
                    world.step(now, None);
                }
            }
        } else if party::is_suspended() {
            self.link = None;
        }
        if !hidden {
            self.hidden_since = None;
        }
    }

    pub fn disconnect(&mut self) {
        self.link = None;
        self.hidden_since = None;
    }

    pub fn follow(&mut self, kind: ActivityKind, build: impl FnOnce(String) -> Option<HubConfig>) {
        let now = party::wall_ms();
        let hidden = party::is_hidden();
        self.visibility(hidden, now);
        let Some(ticket) = WorkshopTicket::current(kind) else {
            self.link = None;
            return;
        };
        if self
            .link
            .as_ref()
            .is_some_and(|l| !ticket.same_member(&l.ticket))
        {
            self.link = None;
        }
        if hidden {
            return;
        }
        if let Some(link) = &mut self.link {
            link.observe(ticket, now);
        } else if let Some(config) = build(ticket.name.clone()) {
            self.link = Some(Link::new(ticket, config, now));
        }
    }

    pub fn change_loadout(&mut self, book: &sim::Spellbook, skin: Option<&content::Skin>) {
        if let Some(link) = &mut self.link
            && (&link.config.loadout.book != book || link.config.loadout.skin.as_ref() != skin)
        {
            let loadout = HubLoadout {
                book: book.clone(),
                skin: skin.cloned(),
            };
            if let Some(world) = &mut link.world
                && world.update_loadout(loadout.clone()).is_err()
            {
                return;
            }
            link.config.loadout = loadout;
        }
    }

    pub fn crafting(&mut self, editing: bool) {
        if let Some(l) = &mut self.link
            && l.crafting != editing
        {
            l.crafting = editing;
            if let Some(world) = &mut l.world {
                if editing {
                    world.step_out_for_crafting();
                } else {
                    world.return_from_crafting();
                }
            }
        }
    }

    pub fn step(&mut self, input: Option<TickInput>) {
        if self.hidden_since.is_none()
            && let Some(l) = &mut self.link
        {
            l.step(party::wall_ms(), input);
        }
    }

    pub fn state(&self) -> State {
        self.link.as_ref().map_or(State::Solo, Link::state)
    }

    pub fn generation(&self) -> u64 {
        self.link.as_ref().map_or(0, |l| l.generation)
    }

    pub fn active(&self) -> bool {
        self.session().is_some_and(|s| s.is_ready())
    }

    pub fn session(&self) -> Option<&HubSession> {
        let l = self.link.as_ref()?;
        matches!(l.route, Route::Following).then_some(())?;
        l.world.as_deref()
    }

    pub fn session_mut(&mut self) -> Option<&mut HubSession> {
        let l = self.link.as_mut()?;
        matches!(l.route, Route::Following).then_some(())?;
        l.world.as_deref_mut()
    }

    pub fn world(&self) -> Option<&Sim> {
        self.session()?.sim()
    }

    pub fn seat(&self) -> Option<SeatId> {
        self.session()?.local_seat()
    }

    pub fn records(&mut self) -> Vec<(sim::TickStats, Vec<SimEvent>)> {
        let Some(l) = &mut self.link else {
            return Vec::new();
        };
        let Some(world) = &mut l.world else {
            return Vec::new();
        };
        world.drain_records()
    }

    /// Visible to QA, with no codes, names, positions of other parties,
    /// credentials or input data. Numbers wider than a JS integer use hex.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn report(&self) -> Option<serde_json::Value> {
        let l = self.link.as_ref()?;
        let session = self.session();
        let hashes: Vec<_> = session
            .map_or(&[][..], HubSession::hash_samples)
            .iter()
            .map(|h| serde_json::json!({"tick":h.tick,"hash":format!("{:016x}",h.hash)}))
            .collect();
        let status = match self.state() {
            State::Seated => "seated",
            State::Watching => "watching",
            State::Crafting => "stepped_out",
            State::Failed | State::Reload => "failed",
            _ => "joining",
        };
        let actors = self.world().map(Sim::artificers).unwrap_or_default();
        Some(serde_json::json!({
            "kind": if l.ticket.kind == ActivityKind::Lab {"lab"} else {"practice"},
            "status": status, "seat": self.seat().map(|s|s.0),
            "tick": session.and_then(HubSession::live_tick).unwrap_or(0),
            "epoch": session.map_or(0,HubSession::epoch),
            "peers": actors.iter().filter(|a|a.seat.is_some()).count(),
            "dummy_count": actors.iter().filter(|a|a.seat.is_none() && a.alive).count(),
            "dummy_x": actors.iter().filter(|a|a.seat.is_none() && a.alive).map(|a|a.pos.x).collect::<Vec<_>>(),
            "casts":session.map_or(0,HubSession::observed_casts), "hashes":hashes, "snapshot_joins":l.snapshots
        }))
    }
}

/// Each player controls their own seat simultaneously. Only change the
/// client projection. The lockstep and its hash always retain the real turn.
pub(crate) fn local_turn(t: &mut TurnView, actors: &[sim::ArtificerView], seat: Option<SeatId>) {
    t.active_seat = seat;
    t.active_artificer = seat.and_then(|id| {
        actors
            .iter()
            .find(|a| a.seat == Some(id) && a.alive)
            .map(|a| a.id)
    });
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod coordinator_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_ack_cannot_republish_a_hangout_after_a_kick() {
        for kind in [ActivityKind::Lab, ActivityKind::Practice] {
            let mut offer = Offer::default();
            let mut slot = None;
            assert!(offer.pending(100, || {
                slot = Some(kind);
                true
            }));
            assert_eq!(slot, Some(kind));
            slot = None; // party kicked someone while State was in transit
            for now in [3100, 6100, 9100, 12100, 15100] {
                let pending = offer.pending(now, || {
                    slot = Some(kind);
                    true
                });
                assert_eq!(pending, now < 12100);
                assert!(slot.is_none());
            }
        }
    }
}

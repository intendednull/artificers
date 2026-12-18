//! Script HTTP completion and party frame ordering. The room host, session,
//! open Sandbox, and membership checks are the ones used by the Artificers client.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use net::{Loopback, RoomHost, Transport, TransportEvent};
use proto::{
    ActivityKind::{self, Lab, Practice},
    BlobHash, ConnId, ErrorCode, MatchStart, MemberId, MemberToken, PartyClientMsg, PartyCode,
    PartyMember, PartySecret, PartyServerMsg, PartyState, Presence, RoomCode, RoomConfig, RoomCore,
    RoomKind, ServerMsg, decode_party_client, derive_party_code, encode,
};
use ui::{PartyOp, shell::PartyService};

use super::{
    ANNOUNCE_TIMEOUT_MS, HIDDEN_LEAVE_MS, HubConfig, HubLoadout, REOPEN_MS, Route, State, Workshop,
    WorkshopTicket,
};
use crate::party::{self, ClientParty, PartyEndpoint};
use crate::relay_link::{self, AnyTransport, Endpoint};

const A: &str = "ARM347";
const B: &str = "GEM468";
const C: &str = "ASH679";

fn room(code: &str) -> RoomCode {
    RoomCode(code.to_owned())
}

type Reply = Rc<Cell<Option<Result<String, String>>>>;

#[derive(Default)]
struct Wire {
    requests: Vec<Reply>,
    parties: Vec<Loopback>,
    rooms: BTreeMap<String, RoomHost<Loopback>>,
    refusals: BTreeMap<String, ErrorCode>,
    dials: Vec<String>,
}

thread_local! {
    static WIRE: RefCell<Wire> = RefCell::default();
}

fn wire<T>(f: impl FnOnce(&mut Wire) -> T) -> T {
    WIRE.with_borrow_mut(f)
}

/// Link owns one endpoint per allocation. Its request handle dies with that
/// route, so a reply for an old request cannot be read from the next endpoint.
#[derive(Default)]
pub(super) struct Allocator(Reply);

impl Endpoint for Allocator {
    fn create(&mut self) {
        wire(|w| w.requests.push(self.0.clone()));
    }

    fn poll_create(&mut self) -> Option<Result<String, String>> {
        self.0.take()
    }

    fn connect(&mut self, code: &str) -> AnyTransport {
        let (client, mut server) = Loopback::pair();
        wire(|w| {
            w.dials.push(code.to_owned());
            if let Some(&code) = w.refusals.get(code) {
                server.send(&encode(&ServerMsg::Error { code })).unwrap();
                server.close();
            } else {
                w.rooms
                    .get_mut(code)
                    .expect("unexpected room dial")
                    .accept(server)
                    .unwrap();
            }
        });
        AnyTransport(Box::new(client))
    }
}

struct PartyWire;

impl PartyEndpoint for PartyWire {
    fn create(&mut self) {
        panic!("test joins existing parties");
    }

    fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
        None
    }

    fn connect(&mut self, _: &PartyCode) -> AnyTransport {
        let (client, server) = Loopback::pair();
        wire(|w| w.parties.push(server));
        AnyTransport(Box::new(client))
    }
}

/// Observe every party socket, including abandoned ones. Never record a
/// handshake, credentials, or arbitrary transport data in a failure report.
fn announcements() -> Vec<(ActivityKind, RoomCode, Option<RoomCode>)> {
    wire(|w| {
        let mut sent = Vec::new();
        for server in &mut w.parties {
            while let Some(event) = server.poll() {
                if let TransportEvent::Message(bytes) = event
                    && let PartyClientMsg::AnnounceActivity {
                        kind,
                        room,
                        replacing,
                    } = decode_party_client(&bytes).unwrap()
                {
                    sent.push((kind, room, replacing));
                }
            }
        }
        sent
    })
}

fn connection_count(code: &str) -> usize {
    wire(|w| w.rooms[code].connections())
}

fn request_count() -> usize {
    wire(|w| w.requests.len())
}

fn abandoned(request: usize) -> bool {
    wire(|w| Rc::strong_count(&w.requests[request]) == 1)
}

fn reply(request: usize, code: &str) {
    wire(|w| w.requests[request].set(Some(Ok(code.to_owned()))));
}

fn pump(now: u64) {
    wire(|w| {
        for host in w.rooms.values_mut() {
            host.pump(now);
        }
    });
}

struct Scenario {
    workshop: Workshop,
    party: ClientParty,
    roster: PartyState,
    config: HubConfig,
    now: u64,
}

/// Use a private native thread even with a single-threaded test runner. The
/// client's thread-local endpoints and party runtime disappear at thread exit.
fn scenario(test: impl FnOnce(&mut Scenario) + Send + 'static) {
    std::thread::spawn(move || {
        relay_link::set_endpoint(Box::<Allocator>::default());
        party::set_party_endpoint(Box::new(PartyWire));
        let tables = crate::play::real_catalog().tables.clone();
        let (_, png) = content::builtin::LEVELS
            .iter()
            .find(|(id, _)| *id == "powder_mill")
            .unwrap();
        let config = HubConfig {
            name: "Juniper".into(),
            loadout: HubLoadout {
                book: tables.default_spellbook.clone(),
                skin: None,
            },
            tables,
            level_blob: content::LevelData::from_png(png)
                .unwrap()
                .to_blob()
                .unwrap(),
            spawn_at: None,
            dummy_at: None,
            no_cooldowns: true,
        };
        let mut party = ClientParty::new(crate::play::Mode::Real);
        let roster = join(&mut party, 1, 1);
        let mut s = Scenario {
            workshop: Workshop::default(),
            party,
            roster,
            config,
            now: 0,
        };
        test(&mut s);
        s.workshop.disconnect();
        s.party.leave();
    })
    .join()
    .expect("Artificers coordinator case failed");
}

fn deliver(party: &mut ClientParty, message: PartyServerMsg) {
    wire(|w| {
        w.parties
            .last_mut()
            .unwrap()
            .send(&encode(&message))
            .unwrap()
    });
    let _ = party.tick();
}

fn join(party: &mut ClientParty, seed: u8, member: u16) -> PartyState {
    let secret = PartySecret([seed; 16]);
    let member_id = MemberId(member);
    let roster = PartyState {
        code: derive_party_code(&secret),
        leader: member_id,
        members: vec![PartyMember {
            id: member_id,
            name: "Juniper".into(),
            online: true,
            presence: Presence::InLab,
        }],
        open: true,
        members_can_launch: false,
        lab: None,
        practice: None,
        game: None,
    };
    let _ = party.op(&PartyOp::Join {
        code: roster.code.clone(),
        name: roster.members[0].name.clone(),
        secret: None,
    });
    deliver(
        party,
        PartyServerMsg::Welcome {
            conn: ConnId(member),
            member_id,
            token: MemberToken([seed.wrapping_add(9); 16]),
            secret,
            state: roster.clone(),
        },
    );
    assert!(WorkshopTicket::current(Lab).is_some());
    roster
}

impl Scenario {
    fn state(&mut self) {
        deliver(&mut self.party, PartyServerMsg::State(self.roster.clone()));
    }

    fn follow(&mut self, kind: ActivityKind) {
        let cfg = &self.config;
        self.workshop.follow(kind, |name| {
            Some(HubConfig {
                name,
                ..cfg.clone()
            })
        });
    }

    fn resolve(&mut self, kind: ActivityKind, code: &str, accepted: bool) {
        deliver(
            &mut self.party,
            PartyServerMsg::ActivityResolved {
                kind,
                room: room(code),
                accepted,
            },
        );
    }

    fn host(&self, code: &str, started: bool) {
        let cfg = RoomConfig::new(room(code), RoomKind::Relay);
        let core = if started {
            let level = BlobHash::of(&self.config.level_blob);
            RoomCore::new_open_session(
                cfg,
                MatchStart {
                    seed: 17,
                    config: crate::hub_net::sandbox_config(),
                    level,
                    seats: vec![],
                },
                vec![(level, self.config.level_blob.clone())],
                self.now,
            )
        } else {
            RoomCore::new(cfg)
        };
        let mut seed = 0u128;
        let host = RoomHost::from_room(
            core,
            Box::new(move || {
                seed += 1;
                seed.to_le_bytes()
            }),
        );
        wire(|w| {
            w.refusals.remove(code);
            w.rooms.insert(code.to_owned(), host);
        });
    }

    // Advance only the coordinator and in-process sequencer, never a real-time
    // sleep. Tests choose separately when to observe the latest party message.
    fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = (self.now + 34).min(end);
            pump(self.now);
            self.workshop
                .link
                .as_mut()
                .expect("missing link")
                .step(self.now, None);
            pump(self.now);
        }
    }

    fn offer(&mut self, code: &str) -> u64 {
        self.host(code, false);
        reply(request_count() - 1, code);
        for _ in 0..16 {
            self.advance(34);
            if let Route::Offering { offer, .. } = &self.workshop.link.as_ref().unwrap().route
                && offer.0.is_some()
            {
                break;
            }
        }
        let link = self.workshop.link.as_ref().unwrap();
        let Route::Offering { offer, .. } = &link.route else {
            panic!("expected a provisional room")
        };
        assert!(link.world.as_ref().unwrap().is_ready());
        assert_eq!(self.workshop.state(), State::Joining);
        assert!(!self.workshop.active());
        assert!(self.workshop.world().is_none());
        assert!(self.workshop.seat().is_none());
        let deadline = offer.0.expect("publication was not submitted");
        assert_eq!(deadline, self.now + ANNOUNCE_TIMEOUT_MS);
        deadline
    }

    fn seated(&mut self, kind: ActivityKind) {
        self.host(A, true);
        match kind {
            Lab => self.roster.lab = Some(room(A)),
            Practice => self.roster.practice = Some(room(A)),
            ActivityKind::Game => unreachable!(),
        }
        self.state();
        self.follow(kind);
        self.advance(250);
        assert_eq!(self.workshop.state(), State::Seated);
        assert!(self.workshop.active());
        assert_eq!(connection_count(A), 1);
    }
}

#[test]
fn changing_parties_discards_a_completed_request_and_delayed_success() {
    scenario(|s| {
        s.follow(Lab);
        let old = WorkshopTicket::current(Lab).unwrap();
        assert_eq!(request_count(), 1);
        // The HTTP reply is ready but has not been polled yet. The next party
        // can have the same member number, activity and empty room slot.
        reply(0, A);
        s.roster = join(&mut s.party, 2, 1);
        s.follow(Lab);
        assert!(abandoned(0));
        assert_eq!(request_count(), 2);
        assert!(!old.announce(room(A)));
        s.advance(68);
        assert!(wire(|w| w.dials.is_empty()));

        s.offer(B);
        assert_eq!(announcements(), [(Lab, room(B), None)]);
        let generation = s.workshop.generation();
        s.resolve(Lab, A, true);
        s.follow(Lab);
        s.advance(68);
        assert!(!s.workshop.active());
        assert!(announcements().is_empty());
        s.roster.lab = Some(room(B));
        s.state();
        s.follow(Lab);
        assert_eq!(s.workshop.state(), State::Seated);
        assert_eq!(s.workshop.generation(), generation);
        assert_eq!(wire(|w| w.dials.clone()), [B]);
    });
}

#[test]
fn canonical_winner_beats_an_in_flight_create_and_another_running_offer() {
    scenario(|s| {
        s.follow(Practice);
        s.host(B, true);
        s.roster.practice = Some(room(B));
        s.state();
        s.follow(Practice);
        assert!(abandoned(0));
        reply(0, A);
        s.advance(200);
        assert_eq!(s.workshop.state(), State::Seated);
        assert_eq!(wire(|w| w.dials.clone()), [B]);
        assert!(announcements().is_empty());

        // Switching activities in the same party must start a distinct link.
        s.follow(Lab);
        s.offer(A);
        assert_eq!(connection_count(B), 0);
        assert_eq!(announcements(), [(Lab, room(A), None)]);
        let provisional = s.workshop.generation();
        for accepted in [true, true, false] {
            s.resolve(Lab, if accepted { A } else { C }, accepted);
            s.follow(Lab);
            s.advance(34);
            assert_eq!(s.workshop.state(), State::Joining);
            assert_eq!(s.workshop.generation(), provisional);
            assert!(!s.workshop.active());
        }
        assert!(announcements().is_empty());

        s.host(C, true);
        s.roster.lab = Some(room(C));
        s.state();
        s.follow(Lab);
        s.advance(250);
        let winner = s.workshop.generation();
        assert_ne!(winner, provisional);
        assert_eq!(connection_count(A), 0);
        assert_eq!(connection_count(C), 1);
        assert_eq!(s.workshop.state(), State::Seated);
        // Neither a stale acknowledgement nor a change to the other activity
        // should dislodge the canonical winning socket.
        s.resolve(Lab, A, true);
        s.roster.practice = None;
        s.state();
        s.follow(Lab);
        s.advance(100);
        assert_eq!(s.workshop.generation(), winner);
        assert_eq!(wire(|w| w.dials.clone()), [B, A, C]);
        assert!(announcements().is_empty());
    });
}

#[test]
fn kicked_member_and_rotated_code_cannot_resurrect_an_offered_room() {
    for kicked in [true, false] {
        scenario(move |s| {
            s.follow(Lab);
            s.offer(A);
            let old = WorkshopTicket::current(Lab).unwrap();
            assert_eq!(announcements(), [(Lab, room(A), None)]);
            if kicked {
                deliver(&mut s.party, PartyServerMsg::Kicked);
            } else {
                let secret = PartySecret([8; 16]);
                s.roster.code = derive_party_code(&secret);
                deliver(
                    &mut s.party,
                    PartyServerMsg::CodeRotated {
                        code: s.roster.code.clone(),
                        secret,
                    },
                );
            }
            assert!(!old.announce(room(A)));
            s.follow(Lab);
            pump(s.now);
            assert_eq!(connection_count(A), 0);
            assert!(!s.workshop.active());
            if kicked {
                assert_eq!(s.workshop.state(), State::Solo);
                assert!(s.workshop.report().is_none());
                assert_eq!(request_count(), 1);
            } else {
                assert_eq!(request_count(), 2);
                s.resolve(Lab, A, true);
                s.state();
                s.follow(Lab);
                s.offer(B);
                assert_eq!(announcements(), [(Lab, room(B), None)]);
            }
            assert!(announcements().is_empty());
        });
    }
}

#[test]
fn code_rotation_preserves_a_following_practice_session() {
    scenario(|s| {
        s.seated(Practice);
        let generation = s.workshop.generation();
        let session = s.workshop.session().unwrap() as *const _;
        let before = s.workshop.report().unwrap();
        let old = WorkshopTicket::current(Practice).unwrap();
        assert_eq!(old.slot, Some(room(A)));

        let secret = PartySecret([8; 16]);
        let rotated = derive_party_code(&secret);
        s.roster.code = rotated.clone();
        deliver(
            &mut s.party,
            PartyServerMsg::CodeRotated {
                code: rotated,
                secret,
            },
        );
        // The rotated roster keeps the same member and canonical Practice slot.
        s.state();
        let current = WorkshopTicket::current(Practice).unwrap();
        assert!(!old.same_member(&current));
        assert!(old.same_member_across_code(&current));
        assert_eq!(current.slot, Some(room(A)));

        s.follow(Practice);
        s.advance(68);
        assert_eq!(s.workshop.generation(), generation);
        assert_eq!(s.workshop.state(), State::Seated);
        assert!(std::ptr::eq(
            session,
            s.workshop.session().unwrap() as *const _
        ));
        assert_eq!(connection_count(A), 1);
        assert_eq!(wire(|w| w.dials.clone()), [A]);
        let link = s.workshop.link.as_ref().unwrap();
        assert!(link.ticket.same_member(&current));
        assert!(!link.ticket.same_member(&old));
        let after = s.workshop.report().unwrap();
        assert_eq!(after["dummy_count"], before["dummy_count"]);
        assert_eq!(after["epoch"], before["epoch"]);
        assert_eq!(after["snapshot_joins"], before["snapshot_joins"]);

        // A kicked member still drops the socket and cannot republish the old room.
        deliver(&mut s.party, PartyServerMsg::Kicked);
        assert!(!old.announce(room(A)));
        s.follow(Practice);
        pump(s.now);
        assert_eq!(s.workshop.state(), State::Solo);
        assert!(s.workshop.world().is_none());
        assert_eq!(connection_count(A), 0);
    });
}

#[test]
fn publication_rechecks_membership_and_the_replaced_slot_after_the_last_follow() {
    for changed in ["member", "slot", "offline", "draining"] {
        scenario(move |s| {
            s.follow(Practice);
            s.host(A, false);
            reply(0, A);
            s.advance(68);
            assert_eq!(connection_count(A), 1);
            assert!(announcements().is_empty());

            // The socket finished allocating. Change the ticket *between*
            // follow and publication, without allowing another follow first.
            match changed {
                "member" => s.roster = join(&mut s.party, 1, 2),
                "slot" => {
                    s.roster.practice = Some(room(B));
                    s.state();
                }
                "offline" => {
                    s.roster.members[0].online = false;
                    s.state();
                }
                _ => deliver(&mut s.party, PartyServerMsg::Draining),
            }
            s.advance(400);
            assert_eq!(s.workshop.state(), State::Failed, "{changed}");
            assert_eq!(connection_count(A), 0);
            assert!(announcements().is_empty());
            s.follow(Practice);
            match changed {
                "member" => {
                    assert_eq!(request_count(), 2);
                    assert_eq!(s.workshop.state(), State::Joining);
                }
                "slot" => {
                    s.host(B, true);
                    s.advance(250);
                    assert_eq!(s.workshop.state(), State::Seated);
                }
                _ => assert_eq!(s.workshop.state(), State::Solo),
            }
        });
    }
}

#[test]
fn only_a_missing_canonical_room_authorizes_replacement() {
    scenario(|s| {
        wire(|w| {
            w.refusals.insert(A.into(), ErrorCode::RoomNotFound);
        });
        s.roster.practice = Some(room(A));
        s.state();
        s.follow(Practice);
        s.advance(100);
        assert_eq!(request_count(), 1);
        assert_eq!(s.workshop.state(), State::Joining);
        assert!(s.workshop.session().is_none());
        let deadline = s.offer(B);
        assert_eq!(announcements(), [(Practice, room(B), Some(room(A)))]);
        assert_eq!(
            WorkshopTicket::current(Practice).unwrap().slot,
            Some(room(A))
        );
        s.advance(deadline - s.now - 1);
        assert_eq!(s.workshop.state(), State::Joining);
        assert_eq!(connection_count(B), 1);
        assert!(announcements().is_empty());

        // Expiry invalidates the socket even if an acknowledgement shows up
        // afterwards. Allocate a new candidate only after the retry window.
        s.advance(1);
        assert_eq!(s.now, deadline);
        assert_eq!(s.workshop.state(), State::Failed);
        assert!(!s.workshop.active());
        assert_eq!(connection_count(B), 0);
        s.resolve(Practice, B, true);
        s.follow(Practice);
        s.advance(REOPEN_MS - 1);
        assert_eq!(request_count(), 1);
        assert_eq!(s.workshop.state(), State::Failed);
        s.advance(1);
        assert_eq!(s.workshop.state(), State::Joining);
        assert_eq!(request_count(), 1);
        // Retry the stored slot first. Only a second explicit refusal
        // permits another allocation against that same stale slot.
        s.advance(68);
        assert_eq!(request_count(), 2);
        assert_eq!(wire(|w| w.dials.clone()), [A, B, A]);
        assert!(announcements().is_empty());
    });
}

#[test]
fn incompatible_versions_and_unapproved_maps_keep_local_fallback_until_the_slot_changes() {
    for mismatch in ["version", "map"] {
        scenario(move |s| {
            if mismatch == "version" {
                wire(|w| {
                    w.refusals.insert(A.into(), ErrorCode::VersionMismatch);
                });
            } else {
                // The running room is real, but its level is not the client's
                // selected arena despite having the same dimensions.
                let original = s.config.level_blob.clone();
                let mut other = content::LevelData::from_blob(&original).unwrap();
                other.meta.title = "Other Workshop".into();
                s.config.level_blob = other.to_blob().unwrap();
                s.host(A, true);
                s.config.level_blob = original;
            }
            s.roster.lab = Some(room(A));
            s.state();
            s.follow(Lab);
            s.advance(250);
            assert_eq!(s.workshop.state(), State::Reload, "{mismatch}");
            assert!(s.workshop.world().is_none());
            assert!(s.workshop.session_mut().is_none());
            assert!(s.workshop.seat().is_none());
            assert_eq!(s.workshop.report().unwrap()["status"], "failed");
            s.follow(Lab);
            s.advance(REOPEN_MS * 2);
            assert_eq!(s.workshop.state(), State::Reload);
            assert_eq!(wire(|w| w.dials.clone()), [A]);
            assert_eq!(request_count(), 0);

            s.host(B, true);
            s.roster.lab = Some(room(B));
            s.state();
            s.follow(Lab);
            s.advance(250);
            assert_eq!(s.workshop.state(), State::Seated);
            assert!(announcements().is_empty());
        });
    }
}

#[test]
fn transient_unavailability_retries_the_same_slot_at_the_deadline() {
    scenario(|s| {
        wire(|w| {
            w.refusals.insert(A.into(), ErrorCode::RoomFull);
        });
        s.roster.lab = Some(room(A));
        s.state();
        s.follow(Lab);
        s.advance(1);
        assert_eq!(s.workshop.state(), State::Failed);
        assert!(s.workshop.session().is_none());
        assert!(!s.workshop.active());
        assert!(s.workshop.world().is_none());
        assert!(s.workshop.records().is_empty());
        s.advance(REOPEN_MS - 1);
        assert_eq!(s.workshop.state(), State::Failed);
        assert_eq!(wire(|w| w.dials.clone()), [A]);
        s.host(A, true);
        s.advance(1);
        assert_eq!(s.workshop.state(), State::Joining);
        s.advance(250);
        assert_eq!(s.workshop.state(), State::Seated);
        assert_eq!(wire(|w| w.dials.clone()), [A, A]);
        assert_eq!(request_count(), 0);
        assert!(announcements().is_empty());
    });
}

#[test]
fn local_practice_edits_survive_an_allocation_failure_and_return_from_crafting() {
    scenario(|s| {
        s.follow(Practice);
        wire(|w| w.requests[0].set(Some(Err("unavailable".into()))));
        s.advance(1);
        assert!(abandoned(0));
        assert_eq!(s.workshop.state(), State::Failed);
        assert!(s.workshop.world().is_none());
        let mut saved = s.config.loadout.book.clone();
        saved.name = "New tools".into();
        s.workshop.change_loadout(&saved, None);
        s.workshop.crafting(true);
        s.advance(REOPEN_MS - 1);
        assert_eq!(request_count(), 1);
        s.advance(1);
        assert_eq!(request_count(), 2);
        s.offer(A);
        assert_eq!(announcements(), [(Practice, room(A), None)]);
        s.roster.practice = Some(room(A));
        s.state();
        s.follow(Practice);
        s.advance(120);
        assert_eq!(s.workshop.state(), State::Crafting);
        assert!(s.workshop.active());
        assert!(s.workshop.seat().is_none());
        s.workshop.crafting(false);
        s.advance(250);
        assert_eq!(s.workshop.state(), State::Seated);
        let seat = usize::from(s.workshop.seat().unwrap().0);
        assert_eq!(s.workshop.session().unwrap().books()[seat], saved);
        assert_eq!(connection_count(A), 1);
    });
}

#[test]
fn expiry_before_publication_does_not_replace_an_unrelated_room() {
    scenario(|s| {
        s.follow(Lab);
        wire(|w| {
            w.refusals.insert(A.into(), ErrorCode::RoomNotFound);
        });
        reply(0, A);
        s.advance(100);
        // RoomNotFound on our unpublished candidate must use ordinary backoff,
        // not immediately try to replace an existing party announcement.
        assert_eq!(s.workshop.state(), State::Failed);
        assert_eq!(request_count(), 1);
        assert!(announcements().is_empty());
        s.host(B, true);
        s.roster.lab = Some(room(B));
        s.state();
        s.follow(Lab);
        s.advance(250);
        assert_eq!(s.workshop.state(), State::Seated);
        assert_eq!(request_count(), 1);
        assert!(announcements().is_empty());
    });
}

#[test]
fn a_frozen_tab_checks_hidden_grace_on_its_first_visible_callback() {
    for elapsed in [
        HIDDEN_LEAVE_MS - 1,
        HIDDEN_LEAVE_MS,
        HIDDEN_LEAVE_MS + 90_000,
    ] {
        scenario(move |s| {
            s.seated(Practice);
            let generation = s.workshop.generation();
            s.workshop.visibility(true, s.now);
            let tick = s.workshop.session().unwrap().live_tick();
            s.workshop.step(Some(sim::TickInput {
                buttons: sim::buttons::RIGHT,
                ..Default::default()
            }));
            assert_eq!(s.workshop.session().unwrap().live_tick(), tick);
            // No heartbeat or render callbacks occur while the tab is frozen.
            s.workshop.visibility(false, s.now + elapsed);
            assert!(s.workshop.hidden_since.is_none());
            // Keep the host clock fixed so its silence timeout cannot cause
            // a false positive for the coordinator closing the socket.
            pump(s.now);
            if elapsed < HIDDEN_LEAVE_MS {
                assert_eq!(s.workshop.state(), State::Seated);
                assert_eq!(s.workshop.generation(), generation);
                assert_eq!(connection_count(A), 1);
            } else {
                assert_eq!(s.workshop.state(), State::Solo);
                assert!(!s.workshop.active());
                assert_eq!(connection_count(A), 0);
                s.follow(Practice);
                s.advance(250);
                assert_eq!(s.workshop.state(), State::Seated);
                assert_ne!(s.workshop.generation(), generation);
                assert_eq!(wire(|w| w.dials.clone()), [A, A]);
            }
        });
    }
}

#[test]
fn hidden_socket_is_dropped_immediately_if_its_ticket_no_longer_matches() {
    for change in ["party", "member", "name", "room"] {
        scenario(move |s| {
            s.seated(Lab);
            s.workshop.visibility(true, s.now);
            match change {
                "party" => s.roster = join(&mut s.party, 2, 1),
                "member" => s.roster = join(&mut s.party, 1, 2),
                "name" => s.roster.members[0].name = "Fern".into(),
                _ => {}
            }
            // Keep the same room for all but the slot case. Name, member or
            // party mismatches must independently invalidate the connection.
            s.roster.lab = Some(room(if change == "room" { B } else { A }));
            s.state();
            s.workshop.visibility(false, s.now + 1);
            pump(s.now);
            assert_eq!(s.workshop.state(), State::Solo, "{change}");
            assert!(s.workshop.world().is_none());
            assert_eq!(connection_count(A), 0);
            assert_eq!(request_count(), 0);
        });
    }
}

#[test]
fn hiding_cancels_provisional_routes_without_waiting_for_the_seat_grace() {
    for offered in [true, false] {
        scenario(move |s| {
            s.follow(Lab);
            if offered {
                s.offer(A);
                assert_eq!(announcements(), [(Lab, room(A), None)]);
            }
            s.workshop.visibility(true, s.now);
            assert!(abandoned(0));
            if offered {
                pump(s.now);
                assert_eq!(connection_count(A), 0);
                s.resolve(Lab, A, true);
            } else {
                reply(0, A);
            }
            s.workshop.visibility(false, s.now + 1);
            s.follow(Lab);
            s.advance(50);
            assert_eq!(request_count(), 2);
            assert_eq!(s.workshop.state(), State::Joining);
            assert!(!s.workshop.active());
            assert!(announcements().is_empty());
        });
    }
}

//! Real TCP/WebSocket end-to-end tests for the Global Persistent Party Layer (`Party-1`).
//!
//! Runs real `relay::Relay` instances (single and two-machine behind `DevProxy`) with real
//! `net::PartySession<WsNative>` clients over loopback TCP sockets.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use net::{
    PartyCredentials, PartyEvent, PartyFailure, PartySession, PartySessionConfig,
    PartySessionState, Transport, WsNative,
};
use proto::{
    ActivityKind, MemberToken, PARTY_MAX_MSG, PARTY_PROTO_VERSION, PartyClientMsg, PartyCode,
    PartyErrorCode, PartySecret, PartyServerMsg, Presence, RoomCode, decode_party_server,
    derive_party_code, encode,
};
use relay::devproxy::DevProxy;
use relay::parties::PartyRateLimits;
use relay::siblings::Siblings;
use relay::{Config, Relay};

// ---------------------------------------------------------------------------------------------
// Test harness helpers

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-party-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, id: &str, siblings: Siblings) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: static_dir(),
        machine_id: id.into(),
        siblings,
        max_rooms: 300,
    }))
    .unwrap()
}

fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &str,
    body: &[u8],
) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    // Write headers and body in one buffer so DevProxy replays carry the body intact.
    let conn = if extra_headers.contains("Connection:") {
        ""
    } else {
        "Connection: close\r\n"
    };
    let mut raw = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{conn}Content-Length: {}\r\n{extra_headers}\r\n",
        body.len()
    )
    .into_bytes();
    raw.extend_from_slice(body);
    s.write_all(&raw).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP response head");
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head, buf[end + 4..].to_vec())
}

fn create_party(addr: SocketAddr) -> (PartyCode, PartySecret) {
    let (status, head, body) = http_req(addr, "POST", "/api/parties", "", b"");
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    assert!(
        head.to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "expected Cache-Control: no-store, got:\n{head}"
    );
    let text = String::from_utf8(body).unwrap();
    let (code, secret) =
        relay::parties::parse_revive_json(text.as_bytes()).expect("valid create_party JSON");
    assert_eq!(code, derive_party_code(&secret));
    (code, secret)
}

fn ws_session(
    base: SocketAddr,
    path_prefix: &'static str,
    cfg: PartySessionConfig,
) -> PartySession<WsNative> {
    PartySession::new(
        cfg,
        Box::new(move |code| WsNative::connect(&format!("ws://{base}{path_prefix}{}", code.0))),
    )
}

fn pump_until(
    sessions: &mut [&mut PartySession<WsNative>],
    t0: Instant,
    timeout_secs: u64,
    what: &str,
    mut cond: impl FnMut(&mut [&mut PartySession<WsNative>]) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while !cond(sessions) {
        if Instant::now() >= deadline {
            let states: Vec<_> = sessions.iter().map(|s| s.state().clone()).collect();
            panic!("timed out waiting for {what}; states={states:?}");
        }
        let now = t0.elapsed().as_millis() as u64;
        for s in sessions.iter_mut() {
            s.pump(now);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_until(timeout_secs: u64, what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while !cond() {
        if Instant::now() >= deadline {
            panic!("timed out waiting for {what}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------------------------------------
// 1. Create, join, presence, activity announcements & race resolution, leader transfer & leave

#[test]
fn party_create_join_presence_activity_and_leader_transfer() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-party-1", Siblings::None);
    let (code, secret) = create_party(relay.addr);
    assert_eq!(relay.parties(), 1);

    let t0 = Instant::now();
    // Alice joins on `/ws/party?party=`, Bob joins on `/ws?party=` (both supported).
    let mut alice = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "Ada"),
    );
    let mut bob = ws_session(
        relay.addr,
        "/ws?party=",
        PartySessionConfig::new(code.clone(), "Bo"),
    );

    pump_until(&mut [&mut alice, &mut bob], t0, 10, "both connected", |s| {
        s[0].state() == &PartySessionState::Connected
            && s[1].state() == &PartySessionState::Connected
            && s[0].party().is_some_and(|p| p.members.len() == 2)
            && s[1].party().is_some_and(|p| p.members.len() == 2)
    });
    assert_eq!(alice.secret(), Some(&secret));
    assert_eq!(bob.secret(), Some(&secret));

    // Presence broadcast.
    alice.set_presence(Presence::InPractice).unwrap();
    bob.set_presence(Presence::AtStation(Presence::STATION_CRAFTING))
        .unwrap();
    pump_until(&mut [&mut alice, &mut bob], t0, 5, "presence synced", |s| {
        let p = s[0].party().unwrap();
        p.members
            .iter()
            .any(|m| m.name == "Ada" && m.presence == Presence::InPractice)
            && p.members.iter().any(|m| {
                m.name == "Bo" && m.presence == Presence::AtStation(Presence::STATION_CRAFTING)
            })
    });

    // Client-spoofed Away is refused.
    alice.set_presence(Presence::Away).unwrap();
    let mut alice_events = Vec::new();
    pump_until(&mut [&mut alice, &mut bob], t0, 5, "Away refused", |s| {
        alice_events.extend(s[0].drain_events());
        alice_events.contains(&PartyEvent::Error(PartyErrorCode::Malformed))
    });

    // Activity announcement race: both announce a Lab room; first wins, second learns stored code.
    // Note: Crockford base32 normalises 'L' -> '1', so "LAB234" -> "1AB234".
    let _ = alice.drain_events();
    let _ = bob.drain_events();
    alice
        .announce_activity(ActivityKind::Lab, RoomCode("LAB234".into()), None)
        .unwrap();
    bob.announce_activity(ActivityKind::Lab, RoomCode("LAB567".into()), None)
        .unwrap();
    let mut a_ev = Vec::new();
    let mut b_ev = Vec::new();
    pump_until(
        &mut [&mut alice, &mut bob],
        t0,
        5,
        "activity race resolved",
        |s| {
            a_ev.extend(s[0].drain_events());
            b_ev.extend(s[1].drain_events());
            let a_got = a_ev.iter().any(|e| {
                matches!(
                    e,
                    PartyEvent::ActivityResolved {
                        kind: ActivityKind::Lab,
                        ..
                    }
                )
            });
            let b_got = b_ev.iter().any(|e| {
                matches!(
                    e,
                    PartyEvent::ActivityResolved {
                        kind: ActivityKind::Lab,
                        ..
                    }
                )
            });
            a_got
                && b_got
                && s[0].party().is_some_and(|p| p.lab.is_some())
                && s[1].party().is_some_and(|p| p.lab.is_some())
        },
    );
    let stored_lab = alice.party().unwrap().lab.clone().unwrap();
    assert_eq!(bob.party().unwrap().lab, Some(stored_lab.clone()));
    assert!(
        stored_lab == RoomCode("1AB234".into()) || stored_lab == RoomCode("1AB567".into()),
        "unexpected stored_lab={stored_lab:?}"
    );

    // Leader forbids non-leaders from launching Games, then transfers leadership.
    let (leader_idx, other_idx) = if alice.is_leader() { (0, 1) } else { (1, 0) };
    let other_id = if other_idx == 0 {
        alice.member_id().unwrap()
    } else {
        bob.member_id().unwrap()
    };
    {
        let leader = if leader_idx == 0 {
            &mut alice
        } else {
            &mut bob
        };
        leader.set_members_can_launch(false).unwrap();
    }
    pump_until(
        &mut [&mut alice, &mut bob],
        t0,
        5,
        "members_can_launch=false",
        |s| s[other_idx].party().is_some_and(|p| !p.members_can_launch),
    );
    {
        let other = if other_idx == 0 { &mut alice } else { &mut bob };
        let _ = other.drain_events();
        other
            .announce_activity(ActivityKind::Game, RoomCode("GM2345".into()), None)
            .unwrap();
    }
    let mut denied_evs = Vec::new();
    pump_until(&mut [&mut alice, &mut bob], t0, 5, "Game denied", |s| {
        denied_evs.extend(s[other_idx].drain_events());
        denied_evs.contains(&PartyEvent::Error(PartyErrorCode::NotLeader))
    });

    // Leader transfers leadership to other, then leaves cleanly.
    {
        let leader = if leader_idx == 0 {
            &mut alice
        } else {
            &mut bob
        };
        leader.transfer_leader(other_id).unwrap();
    }
    pump_until(
        &mut [&mut alice, &mut bob],
        t0,
        5,
        "leadership transferred",
        |s| s[other_idx].is_leader(),
    );
    if leader_idx == 0 {
        alice.leave();
    } else {
        bob.leave();
    }
    pump_until(&mut [&mut alice, &mut bob], t0, 5, "member left", |s| {
        s[other_idx].party().is_some_and(|p| p.members.len() == 1)
    });
}

// ---------------------------------------------------------------------------------------------
// 2. Kick rotates code & secret, invalidates token, blocks rejoin, updates remaining members

#[test]
fn kick_rotates_code_invalidates_token_and_blocks_rejoin() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-kick", Siblings::None);
    let (old_code, old_secret) = create_party(relay.addr);
    let t0 = Instant::now();

    let mut leader = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(old_code.clone(), "Leader"),
    );
    pump_until(&mut [&mut leader], t0, 5, "leader joins first", |s| {
        s[0].state() == &PartySessionState::Connected && s[0].is_leader()
    });

    let mut target = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(old_code.clone(), "Target"),
    );
    let mut friend_cfg = PartySessionConfig::new(old_code.clone(), "Friend");
    friend_cfg.hidden_idle_ms = 100;
    let mut friend = ws_session(relay.addr, "/ws/party?party=", friend_cfg);
    pump_until(
        &mut [&mut leader, &mut target, &mut friend],
        t0,
        10,
        "all 3 connected",
        |s| {
            s.iter().all(|c| {
                c.state() == &PartySessionState::Connected
                    && c.party().is_some_and(|p| p.members.len() == 3)
            })
        },
    );

    let target_id = target.member_id().unwrap();
    let target_old_token = target.token().cloned().unwrap();
    let _ = friend.drain_events();

    // Leader kicks Target.
    leader.kick(target_id).unwrap();
    let mut friend_evs = Vec::new();
    pump_until(
        &mut [&mut leader, &mut target, &mut friend],
        t0,
        5,
        "kick + rotation propagated",
        |s| {
            friend_evs.extend(s[2].drain_events());
            s[1].state() == &PartySessionState::Kicked
                && s[0].code() != &old_code
                && s[2].code() == s[0].code()
                && friend_evs
                    .iter()
                    .any(|e| matches!(e, PartyEvent::CodeRotated { .. }))
        },
    );
    let new_code = leader.code().clone();
    assert_ne!(new_code, old_code);
    assert!(target.credentials().is_none());

    // 1) Kicked member cannot rejoin old code (no secret -> PartyNotFound).
    let mut retry_old = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(old_code.clone(), "Target"),
    );
    pump_until(&mut [&mut retry_old], t0, 5, "old code refused", |s| {
        matches!(s[0].state(), PartySessionState::Failed(_))
    });
    assert_eq!(
        retry_old.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::PartyNotFound))
    );

    // 2) Kicked member cannot rejoin NEW code with their invalidated token -> BadToken.
    let mut cfg_tok = PartySessionConfig::new(new_code.clone(), "Target");
    cfg_tok.token = Some(target_old_token);
    let mut retry_tok = ws_session(relay.addr, "/ws/party?party=", cfg_tok);
    pump_until(&mut [&mut retry_tok], t0, 5, "old token refused", |s| {
        matches!(s[0].state(), PartySessionState::Failed(_))
    });
    assert_eq!(
        retry_tok.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::BadToken))
    );

    // 3) Kicked member cannot rejoin NEW code with old PartySecret -> BadRevivalProof.
    let mut cfg_sec = PartySessionConfig::new(new_code.clone(), "Target");
    cfg_sec.secret = Some(old_secret);
    let mut retry_sec = ws_session(relay.addr, "/ws/party?party=", cfg_sec);
    pump_until(&mut [&mut retry_sec], t0, 5, "old secret refused", |s| {
        matches!(s[0].state(), PartySessionState::Failed(_))
    });
    assert_eq!(
        retry_sec.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::BadRevivalProof))
    );

    // 4) Remaining member (Friend) drops idle and silently reconnects to the NEW rotated code!
    let now = t0.elapsed().as_millis() as u64;
    friend.on_hidden(now);
    pump_until(
        &mut [&mut leader, &mut friend],
        t0,
        5,
        "friend idle hidden",
        |s| s[1].state() == &PartySessionState::IdleHidden,
    );
    let now2 = t0.elapsed().as_millis() as u64;
    friend.on_visible(now2);
    pump_until(
        &mut [&mut leader, &mut friend],
        t0,
        5,
        "friend reconnected to rotated code",
        |s| {
            s[1].state() == &PartySessionState::Connected
                && s[1].code() == &new_code
                && s[0]
                    .party()
                    .is_some_and(|p| p.members.iter().filter(|m| m.online).count() == 2)
        },
    );
}

// ---------------------------------------------------------------------------------------------
// 3. Empty party revival (HTTP + direct WS) & forged secret rejection

#[test]
fn empty_party_revival_http_and_ws_and_forged_secret_rejected() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-revive", Siblings::None);
    relay.set_party_idle_ttl_ms(120);
    let (code, secret) = create_party(relay.addr);
    let t0 = Instant::now();

    let mut p1 = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "Ada"),
    );
    let mut p2 = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "Bo"),
    );
    pump_until(&mut [&mut p1, &mut p2], t0, 5, "both joined", |s| {
        s[0].state() == &PartySessionState::Connected
            && s[1].state() == &PartySessionState::Connected
    });
    let creds1: PartyCredentials = p1.credentials().unwrap();
    let creds2: PartyCredentials = p2.credentials().unwrap();

    // Both disconnect abruptly (dropping sessions without Leave) -> party expires from relay.
    drop(p1);
    drop(p2);
    wait_until(5, "party expired from relay memory", || {
        relay.parties() == 0
    });

    // Forged secret on HTTP `/api/parties/revive` -> 403 Forbidden.
    let bad_secret = PartySecret([0x55; 16]);
    let bad_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        code.0,
        bad_secret.to_hex()
    );
    let (status, _, _) = http_req(
        relay.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        bad_body.as_bytes(),
    );
    assert_eq!(status, 403);
    assert_eq!(relay.parties(), 0);

    // Forged secret on WS `/ws/party?party=` -> BadRevivalProof.
    let mut bad_cfg = PartySessionConfig::new(code.clone(), "Attacker");
    bad_cfg.secret = Some(bad_secret);
    let mut attacker = ws_session(relay.addr, "/ws/party?party=", bad_cfg);
    pump_until(
        &mut [&mut attacker],
        t0,
        5,
        "forged WS revive rejected",
        |s| matches!(s[0].state(), PartySessionState::Failed(_)),
    );
    assert_eq!(
        attacker.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::BadRevivalProof))
    );
    assert_eq!(relay.parties(), 0);

    // Valid direct WS revival by P1 (with stored stale token + valid PartySecret).
    let mut p1_back = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::with_credentials(creds1.clone(), "Ada"),
    );
    pump_until(
        &mut [&mut p1_back],
        t0,
        5,
        "P1 revived party over WS",
        |s| s[0].state() == &PartySessionState::Connected,
    );
    assert_eq!(relay.parties(), 1);
    assert_eq!(p1_back.code(), &code);
    // Revived party issues fresh tokens.
    assert_ne!(p1_back.token().unwrap(), &creds1.token);

    // P1 closes the party; P2 returns with stale old token + valid PartySecret -> still admitted!
    p1_back.set_open(false).unwrap();
    pump_until(&mut [&mut p1_back], t0, 5, "party closed", |s| {
        s[0].party().is_some_and(|p| !p.open)
    });
    let mut p2_back = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::with_credentials(creds2, "Bo"),
    );
    pump_until(
        &mut [&mut p1_back, &mut p2_back],
        t0,
        5,
        "P2 admitted as returning secret holder",
        |s| {
            s[1].state() == &PartySessionState::Connected
                && s[0].party().is_some_and(|p| p.members.len() == 2)
        },
    );

    // HTTP `/api/parties/revive` when already alive -> 200 revived:false.
    let good_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        code.0,
        secret.to_hex()
    );
    let (status, _, body) = http_req(
        relay.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        good_body.as_bytes(),
    );
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("\"revived\":false"));

    // Expire again and revive via HTTP `/api/parties/revive` -> 201 revived:true.
    drop(p1_back);
    drop(p2_back);
    wait_until(5, "party expired second time", || relay.parties() == 0);
    let (status, _, body) = http_req(
        relay.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        good_body.as_bytes(),
    );
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("\"revived\":true"));
    assert_eq!(relay.parties(), 1);
}

// ---------------------------------------------------------------------------------------------
// 4. Multi-machine sibling fly-replay routing, drain handoff, and simultaneous revival tie-break

#[test]
fn two_relays_fly_replay_drain_handoff_and_revival_tiebreak() {
    let rt = runtime();

    // Start two relays that know each other's internal addresses (bind A first, discover via static).
    // Mirror `e2e.rs`: bind a free internal port for B up front or spin up both via known ports.
    let probe_b = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let b_int = probe_b.local_addr().unwrap();
    drop(probe_b);

    let m_a = start_relay(&rt, "m-a", Siblings::Static(vec![b_int.to_string()]));
    let m_b = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: b_int.to_string(),
            static_dir: static_dir(),
            machine_id: "m-b".into(),
            siblings: Siblings::Static(vec![m_a.internal_addr.to_string()]),
            max_rooms: 300,
        }))
        .unwrap();

    let proxy = DevProxy::new(vec![("m-a".into(), m_a.addr), ("m-b".into(), m_b.addr)]);
    let proxy_addr = rt.block_on(async {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(proxy.clone().run(l));
        a
    });

    // Create party directly on m-a; both players connect through DevProxy so one hits m-b and
    // must be replayed to m-a via `fly-replay: instance=m-a`!
    let (code, secret) = create_party(m_a.addr);
    assert_eq!(m_a.parties(), 1);
    assert_eq!(m_b.parties(), 0);

    let t0 = Instant::now();
    let mut p1 = ws_session(
        proxy_addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "Ada"),
    );
    let mut p2 = ws_session(
        proxy_addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "Bo"),
    );
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        10,
        "both connected via proxy",
        |s| {
            s[0].state() == &PartySessionState::Connected
                && s[1].state() == &PartySessionState::Connected
                && s[0].party().is_some_and(|p| p.members.len() == 2)
        },
    );
    assert!(
        proxy.stats.replays.load(Ordering::Relaxed) >= 1,
        "expected at least one fly-replay across m-a/m-b"
    );

    // Record tokens, announce a Practice room, close party, then drain m-a!
    let p1_id = p1.member_id().unwrap();
    let p2_id = p2.member_id().unwrap();
    let p1_tok = p1.token().cloned().unwrap();
    let p2_tok = p2.token().cloned().unwrap();
    let leader = if p1.is_leader() { &mut p1 } else { &mut p2 };
    leader
        .announce_activity(ActivityKind::Practice, RoomCode("PRC234".into()), None)
        .unwrap();
    leader.set_open(false).unwrap();
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        5,
        "practice & closed set",
        |s| {
            s[0].party()
                .is_some_and(|p| p.practice == Some(RoomCode("PRC234".into())) && !p.open)
        },
    );

    // Drain m-a -> party hands off to m-b over `/internal/adopt?party=` and both clients silently
    // reconnect to m-b keeping their exact tokens, ids, activities, and closed flag!
    let _ = p1.drain_events();
    let _ = p2.drain_events();
    m_a.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), m_a.drained())
            .await
            .expect("m-a drained");
    });
    assert_eq!(m_a.parties(), 0);
    assert_eq!(m_b.parties(), 1);

    let mut p1_reconn = false;
    let mut p2_reconn = false;
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        10,
        "both reconnected after drain handoff to m-b",
        |s| {
            if s[0].drain_events().contains(&PartyEvent::Reconnected) {
                p1_reconn = true;
            }
            if s[1].drain_events().contains(&PartyEvent::Reconnected) {
                p2_reconn = true;
            }
            p1_reconn
                && p2_reconn
                && s[0].state() == &PartySessionState::Connected
                && s[1].state() == &PartySessionState::Connected
        },
    );
    assert_eq!(p1.member_id(), Some(p1_id));
    assert_eq!(p2.member_id(), Some(p2_id));
    assert_eq!(p1.token(), Some(&p1_tok));
    assert_eq!(p2.token(), Some(&p2_tok));
    assert_eq!(
        p1.party().unwrap().practice,
        Some(RoomCode("PRC234".into()))
    );
    assert!(!p1.party().unwrap().open);

    // Simultaneous revival tie-break on two fresh relays (`m-1` < `m-2`):
    let probe_2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let m2_int = probe_2.local_addr().unwrap();
    drop(probe_2);
    let m_1 = start_relay(&rt, "m-1", Siblings::Static(vec![m2_int.to_string()]));
    let m_2 = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: m2_int.to_string(),
            static_dir: static_dir(),
            machine_id: "m-2".into(),
            siblings: Siblings::Static(vec![m_1.internal_addr.to_string()]),
            max_rooms: 300,
        }))
        .unwrap();

    // Revive directly on m-1 first, then hit m-2's `/api/parties/revive` (not replayed):
    // m-2 detects m-1 owns it and responds with `fly-replay: instance=m-1`.
    let body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        code.0,
        secret.to_hex()
    );
    let (st1, _, _) = http_req(
        m_1.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        body.as_bytes(),
    );
    assert_eq!(st1, 201);
    let (st2, head2, _) = http_req(
        m_2.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        body.as_bytes(),
    );
    assert_eq!(st2, 409, "expected fly-replay conflict on m-2");
    assert!(
        head2
            .to_ascii_lowercase()
            .contains("fly-replay: instance=m-1"),
        "expected fly-replay to lower machine m-1, got:\n{head2}"
    );
    assert_eq!(m_1.parties(), 1);
    assert_eq!(m_2.parties(), 0);
}

// ---------------------------------------------------------------------------------------------
// 5. 5-min hidden-tab idle disconnect (short test timer) + silent auto-rejoin (live & expired)

#[test]
fn hidden_tab_idle_disconnect_and_silent_auto_rejoin_live_and_expired() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-idle", Siblings::None);
    relay.set_party_idle_ttl_ms(200);
    let (code, _secret) = create_party(relay.addr);
    let t0 = Instant::now();

    let mut c1 = PartySessionConfig::new(code.clone(), "Ada");
    c1.hidden_idle_ms = 120;
    let mut c2 = PartySessionConfig::new(code, "Bo");
    c2.hidden_idle_ms = 120;
    let mut p1 = ws_session(relay.addr, "/ws/party?party=", c1);
    let mut p2 = ws_session(relay.addr, "/ws/party?party=", c2);

    pump_until(&mut [&mut p1, &mut p2], t0, 5, "both connected", |s| {
        s[0].state() == &PartySessionState::Connected
            && s[1].state() == &PartySessionState::Connected
            && s[1].party().is_some_and(|p| p.members.len() == 2)
    });
    let p1_id = p1.member_id().unwrap();
    let p1_tok = p1.token().cloned().unwrap();

    // Part A: Hide P1 while P2 stays active -> P1 drops to IdleHidden, P2 sees P1 Away,
    // then P1 returns and silently rejoins the LIVE party with its original slot & token.
    let now = t0.elapsed().as_millis() as u64;
    p1.on_hidden(now);
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        5,
        "P1 idle hidden + Away",
        |s| {
            s[0].state() == &PartySessionState::IdleHidden
                && s[1].party().is_some_and(|p| {
                    p.members
                        .iter()
                        .any(|m| m.id == p1_id && !m.online && m.presence == Presence::Away)
                })
        },
    );
    let now2 = t0.elapsed().as_millis() as u64;
    p1.on_visible(now2);
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        5,
        "P1 silently rejoined live party",
        |s| {
            s[0].state() == &PartySessionState::Connected
                && s[1].party().is_some_and(|p| {
                    p.members
                        .iter()
                        .any(|m| m.id == p1_id && m.online && m.presence == Presence::InLab)
                })
        },
    );
    assert_eq!(p1.member_id(), Some(p1_id));
    assert_eq!(p1.token(), Some(&p1_tok));

    // Part B: Hide BOTH tabs -> both drop cleanly -> party expires on relay -> P1 returns and
    // silently REVIVES the party over WS, then P2 returns and silently rejoins!
    let now3 = t0.elapsed().as_millis() as u64;
    p1.on_hidden(now3);
    p2.on_hidden(now3);
    pump_until(&mut [&mut p1, &mut p2], t0, 5, "both idle hidden", |s| {
        s[0].state() == &PartySessionState::IdleHidden
            && s[1].state() == &PartySessionState::IdleHidden
    });
    wait_until(5, "party expired while both hidden", || {
        relay.parties() == 0
    });

    let now4 = t0.elapsed().as_millis() as u64;
    p1.on_visible(now4);
    pump_until(
        &mut [&mut p1],
        t0,
        5,
        "P1 silently revived expired party",
        |s| s[0].state() == &PartySessionState::Connected,
    );
    assert_eq!(relay.parties(), 1);

    let now5 = t0.elapsed().as_millis() as u64;
    p2.on_visible(now5);
    pump_until(
        &mut [&mut p1, &mut p2],
        t0,
        5,
        "P2 silently joined revived party",
        |s| {
            s[1].state() == &PartySessionState::Connected
                && s[0].party().is_some_and(|p| p.members.len() == 2)
                && s[1].party().is_some_and(|p| p.members.len() == 2)
        },
    );
}

// ---------------------------------------------------------------------------------------------
// 6. Security: cap 8, malformed/oversized frames, and per-IP rate limits (create + anti-enum)

#[test]
fn party_cap_eight_malformed_frames_and_per_ip_rate_limits() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-sec", Siblings::None);
    let (code, _) = create_party(relay.addr);
    let t0 = Instant::now();

    // 8 members join; 9th is refused with PartyFull.
    let mut members: Vec<PartySession<WsNative>> = (1..=8)
        .map(|i| {
            ws_session(
                relay.addr,
                "/ws/party?party=",
                PartySessionConfig::new(code.clone(), &format!("M{i}")),
            )
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !members
        .iter()
        .all(|m| m.state() == &PartySessionState::Connected)
    {
        assert!(Instant::now() < deadline, "timed out connecting 8 members");
        let now = t0.elapsed().as_millis() as u64;
        for m in &mut members {
            m.pump(now);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut ninth = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(code.clone(), "M9"),
    );
    pump_until(
        &mut [&mut ninth],
        t0,
        5,
        "9th refused with PartyFull",
        |s| matches!(s[0].state(), PartySessionState::Failed(_)),
    );
    assert_eq!(
        ninth.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::PartyFull))
    );

    // Oversized & malformed raw frames never crash the relay.
    let mut bad_ws = WsNative::connect(&format!("ws://{}/ws/party?party={}", relay.addr, code.0));
    let mut opened = false;
    let d2 = Instant::now() + Duration::from_secs(3);
    while Instant::now() < d2 {
        match bad_ws.poll() {
            Some(net::TransportEvent::Open) => {
                opened = true;
                let _ = bad_ws.send(&vec![0xffu8; PARTY_MAX_MSG as usize + 50]);
            }
            Some(net::TransportEvent::Closed(_)) => break,
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(opened);

    // Still healthy and existing members stay connected.
    let (hz, _, body) = http_req(relay.addr, "GET", "/healthz", "", b"");
    assert_eq!(hz, 200);
    assert!(String::from_utf8_lossy(&body).contains("parties=1"));

    // Per-IP creation rate limit & untrusted Fly-Client-IP spoofing protection.
    let relay_rl = start_relay(&rt, "m-rl", Siblings::None);
    relay_rl.set_trust_fly_client_ip(false);
    relay_rl.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 2,
        connect_per_window: 20,
        auth_failures_per_window: 2,
    });
    let (rl_code, _) = create_party(relay_rl.addr);
    let mut legit_cfg = PartySessionConfig::new(rl_code.clone(), "Legit");
    legit_cfg.hidden_idle_ms = 80;
    let mut legit = ws_session(relay_rl.addr, "/ws/party?party=", legit_cfg);
    pump_until(&mut [&mut legit], t0, 5, "legit member joins", |s| {
        s[0].state() == &PartySessionState::Connected
    });
    // Hide Legit so it will need to reconnect with its valid token after auth-blocking fires.
    let now_h = t0.elapsed().as_millis() as u64;
    legit.on_hidden(now_h);
    pump_until(&mut [&mut legit], t0, 5, "legit hidden", |s| {
        s[0].state() == &PartySessionState::IdleHidden
    });

    assert_eq!(
        http_req(relay_rl.addr, "POST", "/api/parties", "", b"").0,
        201
    );
    // 3rd from same IP -> 429, even when spoofing Fly-Client-IP because trust_fly_client_ip=false!
    assert_eq!(
        http_req(
            relay_rl.addr,
            "POST",
            "/api/parties",
            "Fly-Client-IP: 203.0.113.99\r\n",
            b""
        )
        .0,
        429
    );
    // When running behind Fly Proxy (trust_fly_client_ip=true), distinct Fly-Client-IP succeeds.
    relay_rl.set_trust_fly_client_ip(true);
    assert_eq!(
        http_req(
            relay_rl.addr,
            "POST",
            "/api/parties",
            "Fly-Client-IP: 203.0.113.99\r\n",
            b""
        )
        .0,
        201
    );

    // L3: Per-IP auth-failure anti-enumeration throttling: 2 bad guesses trigger throttling,
    // returning `RateLimited` identically for unknown codes AND tokenless/bad-token probes on
    // live codes (zero oracle), HTTP `/api/parties/revive` returns 429, YET a legitimate member
    // on the same shared NAT with a valid `MemberToken` STILL reconnects cleanly!
    let bogus = PartyCode("ZZZZZ23456789".into());
    for attempt in 0..2 {
        let mut ws = WsNative::connect(&format!(
            "ws://{}/ws/party?party={}",
            relay_rl.addr, bogus.0
        ));
        let hello = encode(&PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: bogus.clone(),
            token: Some(MemberToken([attempt; 16])),
            secret: None,
            name: "Enum".into(),
        });
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            match ws.poll() {
                Some(net::TransportEvent::Open) => {
                    let _ = ws.send(&hello);
                }
                Some(net::TransportEvent::Closed(_)) => break,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    // 3rd attempt on unknown code -> PartyErrorCode::RateLimited.
    let recv_first_err = |target_code: &PartyCode, token: Option<MemberToken>| -> PartyErrorCode {
        let mut ws = WsNative::connect(&format!(
            "ws://{}/ws/party?party={}",
            relay_rl.addr, target_code.0
        ));
        let hello = encode(&PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: target_code.clone(),
            token,
            secret: None,
            name: "Probe".into(),
        });
        let end = Instant::now() + Duration::from_secs(3);
        let mut sent = false;
        while Instant::now() < end {
            match ws.poll() {
                Some(net::TransportEvent::Open) if !sent => {
                    sent = true;
                    let _ = ws.send(&hello);
                }
                Some(net::TransportEvent::Message(b)) => {
                    if let Ok(PartyServerMsg::Error { code }) = decode_party_server(&b) {
                        return code;
                    }
                }
                Some(net::TransportEvent::Closed(_)) => break,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("expected Error frame");
    };
    assert_eq!(recv_first_err(&bogus, None), PartyErrorCode::RateLimited);
    // Tokenless probe AND bad-token probe on LIVE party ALSO return RateLimited (zero oracle!).
    assert_eq!(recv_first_err(&rl_code, None), PartyErrorCode::RateLimited);
    assert_eq!(
        recv_first_err(&rl_code, Some(MemberToken([0xee; 16]))),
        PartyErrorCode::RateLimited
    );
    // HTTP `/api/parties/revive` from the blocked IP returns 429.
    assert_eq!(
        http_req(relay_rl.addr, "POST", "/api/parties/revive", "", b"{}").0,
        429
    );
    // Legitimate shared-NAT member with valid MemberToken STILL reconnects cleanly!
    let now_v = t0.elapsed().as_millis() as u64;
    legit.on_visible(now_v);
    pump_until(
        &mut [&mut legit],
        t0,
        5,
        "valid-token member reconnects through shared-NAT throttle",
        |s| s[0].state() == &PartySessionState::Connected,
    );
}

// ---------------------------------------------------------------------------------------------
// 7. H1 regression: retired-code alias lets offline friend reclaim & blocks kicked hijack

#[test]
fn retired_code_alias_lets_offline_friend_rejoin_and_blocks_kicked_hijack() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-h1", Siblings::None);
    let (old_code, old_secret) = create_party(relay.addr);
    let t0 = Instant::now();

    let mut leader = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(old_code.clone(), "Leader"),
    );
    pump_until(&mut [&mut leader], t0, 5, "leader joins", |s| {
        s[0].state() == &PartySessionState::Connected && s[0].is_leader()
    });

    let mut target = ws_session(
        relay.addr,
        "/ws/party?party=",
        PartySessionConfig::new(old_code.clone(), "Target"),
    );
    let mut friend_cfg = PartySessionConfig::new(old_code.clone(), "Friend");
    friend_cfg.hidden_idle_ms = 80;
    let mut friend = ws_session(relay.addr, "/ws/party?party=", friend_cfg);
    pump_until(
        &mut [&mut leader, &mut target, &mut friend],
        t0,
        10,
        "all 3 connected",
        |s| {
            s.iter().all(|c| {
                c.state() == &PartySessionState::Connected
                    && c.party().is_some_and(|p| p.members.len() == 3)
            })
        },
    );
    let target_id = target.member_id().unwrap();
    let target_old_token = target.token().cloned().unwrap();

    // Friend goes offline BEFORE the kick so Friend still holds only `(old_code, old_secret, token)`.
    let now_h = t0.elapsed().as_millis() as u64;
    friend.on_hidden(now_h);
    pump_until(
        &mut [&mut leader, &mut friend],
        t0,
        5,
        "friend offline before kick",
        |s| s[1].state() == &PartySessionState::IdleHidden,
    );
    let _ = friend.drain_events();

    // Leader kicks Target -> rotates code, keeps old_code as a retired alias.
    leader.kick(target_id).unwrap();
    pump_until(
        &mut [&mut leader, &mut target],
        t0,
        5,
        "target kicked",
        |s| s[1].state() == &PartySessionState::Kicked && s[0].code() != &old_code,
    );
    let new_code = leader.code().clone();
    let new_secret = leader.secret().cloned().unwrap();
    assert_eq!(relay.parties(), 1); // alias does NOT double-count party!

    // Kicked member tries HTTP `/api/parties/revive` on old_code with old_secret -> 403 Forbidden!
    let hijack_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        old_code.0,
        old_secret.to_hex()
    );
    assert_eq!(
        http_req(
            relay.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            hijack_body.as_bytes()
        )
        .0,
        403
    );

    // Kicked member tries direct WS revival on old_code with old_secret -> PartyNotFound!
    let mut cfg_kicked = PartySessionConfig::new(old_code.clone(), "Target");
    cfg_kicked.token = Some(target_old_token);
    cfg_kicked.secret = Some(old_secret);
    let mut kicked_retry = ws_session(relay.addr, "/ws/party?party=", cfg_kicked);
    pump_until(
        &mut [&mut kicked_retry],
        t0,
        5,
        "kicked member refused on retired code",
        |s| matches!(s[0].state(), PartySessionState::Failed(_)),
    );
    assert_eq!(
        kicked_retry.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::PartyNotFound))
    );

    // Offline non-kicked Friend returns -> dials old_code with valid MemberToken + stale old_secret
    // -> reclaims slot, automatically adopts rotated new_code + new_secret, and emits CodeRotated!
    let now_v = t0.elapsed().as_millis() as u64;
    friend.on_visible(now_v);
    let mut friend_evs = Vec::new();
    pump_until(
        &mut [&mut leader, &mut friend],
        t0,
        5,
        "offline friend reclaimed via retired code",
        |s| {
            friend_evs.extend(s[1].drain_events());
            s[1].state() == &PartySessionState::Connected && s[1].code() == &new_code
        },
    );
    assert_eq!(friend.secret(), Some(&new_secret));
    assert!(friend_evs.contains(&PartyEvent::CodeRotated { code: new_code }));
}

// ---------------------------------------------------------------------------------------------
// 8. H2 regression: 30s unjoined expiry + WS cold revival charges per-IP create budget

#[test]
fn unjoined_party_expires_fast_and_ws_revival_charges_create_budget() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-h2", Siblings::None);
    relay.set_trust_fly_client_ip(false);
    relay.set_party_idle_ttl_ms(60_000);
    relay.set_party_unjoined_ttl_ms(120);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 1,
        connect_per_window: 20,
        auth_failures_per_window: 10,
    });

    // HTTP-created party nobody joins expires in unjoined_ttl_ms (120 ms), NOT idle_ttl_ms (60 s)!
    let (code, secret) = create_party(relay.addr);
    assert_eq!(relay.parties(), 1);
    wait_until(3, "unjoined party expired quickly", || relay.parties() == 0);

    // Create budget (1/window) is already spent; attempting direct WS revival from the same IP is
    // refused with RateLimited (H2: WS revival charges allow_create!).
    let t0 = Instant::now();
    let mut cfg = PartySessionConfig::new(code, "Reviver");
    cfg.secret = Some(secret);
    let mut s = ws_session(relay.addr, "/ws/party?party=", cfg);
    let mut evs = Vec::new();
    pump_until(&mut [&mut s], t0, 5, "WS revival rate-limited", |sess| {
        evs.extend(sess[0].drain_events());
        evs.contains(&PartyEvent::Error(PartyErrorCode::RateLimited))
    });
    assert_eq!(relay.parties(), 0);
}

// ---------------------------------------------------------------------------------------------
// 9. H3 regression: Ping-only WS closes at hello deadline & >16 un-welcomed conns capped

#[test]
fn ping_only_ws_closes_at_hello_deadline_and_unwelcomed_cap_enforced() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-h3", Siblings::None);
    relay.set_party_hello_timeout_ms(200);
    let (code, _) = create_party(relay.addr);

    // Open a raw RFC 6455 WebSocket to `/ws/party?party=<code>`, spam Ping frames every 30 ms
    // without ever sending `Hello`, and assert the relay still closes it after the 200 ms deadline!
    let mut tcp = TcpStream::connect(relay.addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let upgrade_req = format!(
        "GET /ws/party?party={} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        code.0, relay.addr
    );
    tcp.write_all(upgrade_req.as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 256];
    let head_deadline = Instant::now() + Duration::from_secs(2);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        assert!(Instant::now() < head_deadline, "upgrade response timed out");
        if let Ok(n) = tcp.read(&mut b)
            && n > 0
        {
            head.extend_from_slice(&b[..n]);
        }
    }
    assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101"));

    // RFC 6455 masked empty Ping frame: FIN|Ping (0x89), MASK|len=0 (0x80), 4-byte mask.
    let ping_frame = [0x89u8, 0x80, 0x12, 0x34, 0x56, 0x78];
    let start = Instant::now();
    let mut saw_close = false;
    while start.elapsed() < Duration::from_secs(2) {
        if tcp.write_all(&ping_frame).is_err() {
            saw_close = true;
            break;
        }
        match tcp.read(&mut b) {
            Ok(0) => {
                saw_close = true;
                break;
            }
            Ok(n) => {
                // Server close frame opcode is 0x88.
                if b[..n].contains(&0x88) {
                    saw_close = true;
                    break;
                }
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        saw_close,
        "relay failed to close ping-only un-welcomed socket past 200 ms hello deadline"
    );

    // Now test the 16-unwelcomed-connections cap on a fresh relay with a longer hello timeout.
    let relay_cap = start_relay(&rt, "m-h3-cap", Siblings::None);
    relay_cap.set_party_hello_timeout_ms(10_000);
    let (cap_code, _) = create_party(relay_cap.addr);
    let url = format!("ws://{}/ws/party?party={}", relay_cap.addr, cap_code.0);

    // Open 16 un-welcomed sockets and wait until all 16 are Open.
    let mut idle: Vec<WsNative> = (0..16).map(|_| WsNative::connect(&url)).collect();
    let mut open_flags = [false; 16];
    let d = Instant::now() + Duration::from_secs(5);
    while !open_flags.iter().all(|&x| x) {
        assert!(Instant::now() < d, "timed out opening 16 sockets");
        for (i, ws) in idle.iter_mut().enumerate() {
            if let Some(net::TransportEvent::Open) = ws.poll() {
                open_flags[i] = true;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // Give party_task one tick to accept all 16 sockets.
    std::thread::sleep(Duration::from_millis(120));

    // R1: A 17th incoming connection (a real member joining!) evicts the oldest un-welcomed socket
    // and succeeds cleanly so squatters cannot lock out real members!
    let t0 = Instant::now();
    let mut real_member = ws_session(
        relay_cap.addr,
        "/ws/party?party=",
        PartySessionConfig::new(cap_code, "RealMember"),
    );
    let mut evicted_count = 0usize;
    pump_until(
        &mut [&mut real_member],
        t0,
        5,
        "17th real member evicts oldest un-welcomed socket and connects",
        |s| {
            for ws in &mut idle {
                if let Some(net::TransportEvent::Closed(_)) = ws.poll() {
                    evicted_count += 1;
                }
            }
            s[0].state() == &PartySessionState::Connected && evicted_count >= 1
        },
    );
    drop(idle);
}

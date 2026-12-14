//! Permanent security hardening regression tests for the Relay Party Service
//! (`R2` per-IP & IPv6 `/56` concurrent caps, `R3` precedence-aware two-Machine revival tie-break,
//! un-welcomed slowloris retirement bounds, pre-hello Ping flood protection, and `Fly-Client-IP`
//! / IPv4-mapped IPv6 extraction hardening).

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use net::{
    PartyEvent, PartyFailure, PartySession, PartySessionConfig, PartySessionState, WsNative,
};
use proto::{
    PARTY_PROTO_VERSION, PartyClientMsg, PartyCode, PartyErrorCode, PartySecret, PartyServerMsg,
    decode_party_server, derive_party_code, encode,
};
use relay::devproxy::DevProxy;
use relay::parties::{PartyConcurrentLimits, PartyLimiter, PartyRateLimits};
use relay::siblings::Siblings;
use relay::{Config, Relay};

// ---------------------------------------------------------------------------------------------
// Helpers

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-party-hard-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, id: &str, siblings: Siblings) -> Relay {
    start_relay_with_internal(rt, id, "127.0.0.1:0", siblings)
}

fn start_relay_with_internal(
    rt: &tokio::runtime::Runtime,
    id: &str,
    internal_addr: &str,
    siblings: Siblings,
) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: internal_addr.into(),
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

fn create_party_with_headers(
    addr: SocketAddr,
    extra_headers: &str,
) -> Result<(PartyCode, PartySecret), u16> {
    let (status, _, body) = http_req(addr, "POST", "/api/parties", extra_headers, b"");
    if status != 201 {
        return Err(status);
    }
    let text = String::from_utf8(body).unwrap();
    let (code, secret) =
        relay::parties::parse_revive_json(text.as_bytes()).expect("valid create_party JSON");
    Ok((code, secret))
}

fn raw_ws_upgrade(addr: SocketAddr, path: &str, extra_headers: &str) -> (u16, TcpStream) {
    let mut tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // Valid 16-zero-byte base64 RFC 6455 nonce (non-secret test constant).
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n{extra_headers}\r\n"
    );
    tcp.write_all(req.as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 256];
    let deadline = Instant::now() + Duration::from_secs(5);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        assert!(Instant::now() < deadline, "WS upgrade timed out");
        let n = tcp.read(&mut b).unwrap();
        assert!(n > 0, "EOF before HTTP response head");
        head.extend_from_slice(&b[..n]);
    }
    let text = String::from_utf8_lossy(&head);
    let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, tcp)
}

fn ws_session(base: SocketAddr, cfg: PartySessionConfig) -> PartySession<WsNative> {
    PartySession::new(
        cfg,
        Box::new(move |code| WsNative::connect(&format!("ws://{base}/ws/party?party={}", code.0))),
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
// 1. R2: Per-IP & IPv6 /56 concurrent party cap across HTTP create, HTTP revive & WS revive

#[test]
fn r2_concurrent_party_cap_enforced_across_http_revive_ws_and_ipv6_56_with_raii_cleanup() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-r2-party", Siblings::None);
    relay.set_trust_fly_client_ip(true);
    relay.set_party_unjoined_ttl_ms(180);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 50,
        auth_failures_per_window: 50,
    });
    relay.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 2,
        parties_per_v6_64: 2,
        parties_per_v6_56: 3,
        sockets_per_v4: 16,
        sockets_per_v6_64: 16,
        sockets_per_v6_56: 32,
    });

    // IPv4 /32 concurrent cap = 2.
    let ip_v4 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    let hdr_v4 = "Fly-Client-IP: 192.0.2.10\r\n";
    assert!(create_party_with_headers(relay.addr, hdr_v4).is_ok());
    assert!(create_party_with_headers(relay.addr, hdr_v4).is_ok());
    assert_eq!(relay.party_active_counts(ip_v4).0, 2);

    // 3rd HTTP create from same IP -> 429 Too Many Requests.
    assert_eq!(create_party_with_headers(relay.addr, hdr_v4), Err(429));

    // HTTP `/api/parties/revive` for a brand-new secret from same IP -> 429 Too Many Requests.
    let rev_secret = PartySecret([0x42; 16]);
    let rev_code = derive_party_code(&rev_secret);
    let rev_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        rev_code.0,
        rev_secret.to_hex()
    );
    let (st, _, _) = http_req(
        relay.addr,
        "POST",
        "/api/parties/revive",
        &format!("Content-Type: application/json\r\n{hdr_v4}"),
        rev_body.as_bytes(),
    );
    assert_eq!(st, 429);

    // Wait for both unjoined parties to expire -> RAII guards drop -> active count returns to 0!
    wait_until(3, "unjoined parties expire and release slots", || {
        relay.parties() == 0 && relay.party_active_counts(ip_v4).0 == 0
    });
    assert!(create_party_with_headers(relay.addr, hdr_v4).is_ok());

    // Direct WS cold revival from loopback peer (trust=false) also enforces parties_per_ip=2!
    let relay_ws = start_relay(&rt, "m-r2-ws-rev", Siblings::None);
    relay_ws.set_trust_fly_client_ip(false);
    relay_ws.set_party_unjoined_ttl_ms(10_000);
    relay_ws.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 50,
        auth_failures_per_window: 50,
    });
    relay_ws.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 2,
        parties_per_v6_64: 2,
        parties_per_v6_56: 3,
        sockets_per_v4: 16,
        sockets_per_v6_64: 16,
        sockets_per_v6_56: 32,
    });
    assert!(create_party_with_headers(relay_ws.addr, "").is_ok());
    assert!(create_party_with_headers(relay_ws.addr, "").is_ok());
    let t0 = Instant::now();
    let mut cfg = PartySessionConfig::new(rev_code, "WsReviver");
    cfg.secret = Some(rev_secret);
    let mut sess = ws_session(relay_ws.addr, cfg);
    let mut evs = Vec::new();
    pump_until(
        &mut [&mut sess],
        t0,
        5,
        "WS revival refused by concurrent party cap",
        |s| {
            evs.extend(s[0].drain_events());
            evs.contains(&PartyEvent::Error(PartyErrorCode::RateLimited))
        },
    );
    assert_eq!(relay_ws.parties(), 2);

    // IPv6 /64 (cap 2) + IPv6 /56 aggregate (cap 3) across multiple /64 subnets!
    let relay_v6 = start_relay(&rt, "m-r2-v6", Siblings::None);
    relay_v6.set_trust_fly_client_ip(true);
    relay_v6.set_party_unjoined_ttl_ms(10_000);
    relay_v6.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 50,
        auth_failures_per_window: 50,
    });
    relay_v6.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 16,
        parties_per_v6_64: 2,
        parties_per_v6_56: 3,
        sockets_per_v4: 96,
        sockets_per_v6_64: 16,
        sockets_per_v6_56: 32,
    });
    assert!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1001::1\r\n")
            .is_ok()
    );
    assert!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1001::2\r\n")
            .is_ok()
    );
    // Same /64 -> 429!
    assert_eq!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1001::3\r\n"),
        Err(429)
    );
    // Different /64 inside the SAME /56 -> 3rd party in /56 succeeds!
    assert!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1002::1\r\n")
            .is_ok()
    );
    // Another fresh /64 inside the SAME /56 -> 429 (blocked by /56 aggregate cap = 3)!
    assert_eq!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1003::1\r\n"),
        Err(429)
    );
    // Different /56 -> succeeds!
    assert!(
        create_party_with_headers(relay_v6.addr, "Fly-Client-IP: 2001:db8:4242:1100::1\r\n")
            .is_ok()
    );
    assert_eq!(relay_v6.parties(), 4);
}

// ---------------------------------------------------------------------------------------------
// 2. R2: Per-IP & IPv6 /56 concurrent socket cap + RAII release on disconnect/timeout

#[test]
fn r2_concurrent_socket_cap_enforced_and_released_on_disconnect_and_ipv6_56() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-r2-sock", Siblings::None);
    relay.set_trust_fly_client_ip(false);
    relay.set_party_hello_timeout_ms(10_000);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 100,
        auth_failures_per_window: 50,
    });
    relay.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 16,
        parties_per_v6_64: 8,
        parties_per_v6_56: 16,
        sockets_per_v4: 3,
        sockets_per_v6_64: 3,
        sockets_per_v6_56: 4,
    });

    let (code, _) = create_party_with_headers(relay.addr, "").unwrap();
    let live_path = format!("/ws/party?party={}", code.0);
    let unknown_path = "/ws/party?party=ZZZZZ23456789";
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);

    // 2 sockets to live party + 1 socket to unknown party = 3/3 concurrent sockets.
    let (s1_code, s1) = raw_ws_upgrade(relay.addr, &live_path, "");
    let (s2_code, s2) = raw_ws_upgrade(relay.addr, &live_path, "");
    let (s3_code, s3) = raw_ws_upgrade(relay.addr, unknown_path, "");
    assert_eq!((s1_code, s2_code, s3_code), (101, 101, 101));
    assert_eq!(relay.party_active_counts(loopback).1, 3);

    // 4th concurrent socket -> refused with HTTP 429 before WS upgrade!
    let (s4_code, _s4) = raw_ws_upgrade(relay.addr, &live_path, "");
    assert_eq!(s4_code, 429);

    // Dropping one socket releases its slot cleanly so a new WS upgrade succeeds.
    drop(s1);
    wait_until(3, "socket slot released on drop", || {
        relay.party_active_counts(loopback).1 == 2
    });
    let (s5_code, s5) = raw_ws_upgrade(relay.addr, &live_path, "");
    assert_eq!(s5_code, 101);
    drop(s2);
    drop(s3);
    drop(s5);
    wait_until(3, "all loopback socket slots released", || {
        relay.party_active_counts(loopback).1 == 0
    });

    // IPv6 /64 (cap 3) + /56 (cap 4) concurrent socket cap via Fly-Client-IP.
    relay.set_trust_fly_client_ip(true);
    let (v1_c, v1) = raw_ws_upgrade(
        relay.addr,
        &live_path,
        "Fly-Client-IP: 2001:db8:cafe:0101::1\r\n",
    );
    let (v2_c, v2) = raw_ws_upgrade(
        relay.addr,
        &live_path,
        "Fly-Client-IP: 2001:db8:cafe:0101::2\r\n",
    );
    let (v3_c, v3) = raw_ws_upgrade(
        relay.addr,
        &live_path,
        "Fly-Client-IP: 2001:db8:cafe:0101::3\r\n",
    );
    assert_eq!((v1_c, v2_c, v3_c), (101, 101, 101));
    // 4th in same /64 -> 429!
    assert_eq!(
        raw_ws_upgrade(
            relay.addr,
            &live_path,
            "Fly-Client-IP: 2001:db8:cafe:0101::4\r\n"
        )
        .0,
        429
    );
    // 1st in sibling /64 within same /56 -> 101 (now 4/4 in /56)!
    let (v4_c, v4) = raw_ws_upgrade(
        relay.addr,
        &live_path,
        "Fly-Client-IP: 2001:db8:cafe:0102::1\r\n",
    );
    assert_eq!(v4_c, 101);
    // Another /64 inside the same /56 -> 429 (blocked by /56 socket cap = 4)!
    assert_eq!(
        raw_ws_upgrade(
            relay.addr,
            &live_path,
            "Fly-Client-IP: 2001:db8:cafe:0103::1\r\n"
        )
        .0,
        429
    );
    // Different /56 -> 101!
    let (v5_c, v5) = raw_ws_upgrade(
        relay.addr,
        &live_path,
        "Fly-Client-IP: 2001:db8:cafe:0200::1\r\n",
    );
    assert_eq!(v5_c, 101);

    drop((v1, v2, v3, v4, v5));
    let v6_a: IpAddr = "2001:db8:cafe:0101::1".parse().unwrap();
    wait_until(3, "all v6 socket slots released", || {
        relay.party_active_counts(v6_a).1 == 0
    });
}

// ---------------------------------------------------------------------------------------------
// 3. R3: Existing party & retired alias ALWAYS beat a revival on a lower-ID Machine

#[test]
fn r3_existing_party_and_retired_alias_beat_lower_machine_id_revival() {
    let rt = runtime();
    let t0 = Instant::now();

    // --- Part A: RetiredAlias on higher-ID `m-b` beats FreshRevival on lower-ID `m-a` ---
    // Reserve `m-b`'s internal address first without binding it yet (simulates 6PN partition).
    let probe_b = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let b_int = probe_b.local_addr().unwrap();
    drop(probe_b);

    // Seed relay creates a real party, joins Leader + Troll, and kicks Troll -> `old_code` becomes
    // a retired alias on `m-seed`, while `new_code` is active.
    let m_seed = start_relay(&rt, "m-seed", Siblings::Static(vec![b_int.to_string()]));
    let (old_code, old_secret) = create_party_with_headers(m_seed.addr, "").unwrap();
    let mut leader = ws_session(
        m_seed.addr,
        PartySessionConfig::new(old_code.clone(), "Leader"),
    );
    pump_until(&mut [&mut leader], t0, 5, "leader connected", |s| {
        s[0].state() == &PartySessionState::Connected && s[0].is_leader()
    });
    let mut troll = ws_session(
        m_seed.addr,
        PartySessionConfig::new(old_code.clone(), "Troll"),
    );
    pump_until(
        &mut [&mut leader, &mut troll],
        t0,
        5,
        "troll connected",
        |s| s[1].state() == &PartySessionState::Connected,
    );
    let troll_id = troll.member_id().unwrap();
    leader.kick(troll_id).unwrap();
    pump_until(
        &mut [&mut leader, &mut troll],
        t0,
        5,
        "troll kicked & code rotated",
        |s| s[1].state() == &PartySessionState::Kicked && s[0].code() != &old_code,
    );

    // While `m-b` is unreachable, lower-ID `m-a` ("m-a" < "m-b") revives `old_code` as FreshRevival!
    let m_a = start_relay(&rt, "m-a", Siblings::Static(vec![b_int.to_string()]));
    m_a.set_party_revival_recheck_ms(40);
    let revive_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        old_code.0,
        old_secret.to_hex()
    );
    let (st_rev, head_rev, _) = http_req(
        m_a.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        revive_body.as_bytes(),
    );
    assert_eq!(st_rev, 201);
    assert!(
        head_rev
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "revive must emit Cache-Control: no-store, got:\n{head_rev}"
    );
    assert_eq!(m_a.parties(), 1);

    // Partition heals: `m-b` starts on `b_int` and adopts the real party from draining `m-seed`
    // (so `m-b` now holds `new_code` as Existing and `old_code` as RetiredAlias).
    let m_b = start_relay_with_internal(
        &rt,
        "m-b",
        &b_int.to_string(),
        Siblings::Static(vec![m_a.internal_addr.to_string()]),
    );
    m_seed.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), m_seed.drained())
            .await
            .expect("m-seed handed off real party to m-b");
    });
    assert_eq!(m_b.parties(), 1);

    // R3: Lower-ID `m-a` (FreshRevival) MUST yield to higher-ID `m-b` (RetiredAlias)!
    wait_until(
        5,
        "lower-id m-a yields FreshRevival to higher-id m-b RetiredAlias",
        || m_a.parties() == 0,
    );
    assert_eq!(m_b.parties(), 1);
    // RAII slot released on yield too!
    assert_eq!(
        m_a.party_active_counts(IpAddr::V4(Ipv4Addr::LOCALHOST)).0,
        0
    );

    // Subsequent HTTP revive of `old_code` on `m-a` sees `m-b`'s RetiredAlias -> 403 Forbidden!
    let (st_blocked, _, _) = http_req(
        m_a.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        revive_body.as_bytes(),
    );
    assert_eq!(st_blocked, 403);
    assert_eq!(m_a.parties(), 0);

    // Subsequent direct WS revive of `old_code` on `m-a`: `m-a` replays to `m-b` (`instance=m-b`)
    // so an offline non-kicked friend can still reclaim, while a kicked troll gets `PartyNotFound`!
    let (ws_st, _ws_s) = raw_ws_upgrade(m_a.addr, &format!("/ws/party?party={}", old_code.0), "");
    assert_eq!(ws_st, 409);
    // Through `DevProxy` (routing `m-a` first), `m-a` replays the kicked troll's WS to `m-b` and
    // `m-b` refuses it with `PartyNotFound`!
    let proxy = DevProxy::new(vec![("m-a".into(), m_a.addr), ("m-b".into(), m_b.addr)]);
    let proxy_addr = rt.block_on(async {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(proxy.clone().run(l));
        a
    });
    let mut cfg_kicked = PartySessionConfig::new(old_code.clone(), "Troll");
    cfg_kicked.secret = Some(old_secret.clone());
    let mut kicked_ws = ws_session(proxy_addr, cfg_kicked);
    pump_until(
        &mut [&mut kicked_ws],
        t0,
        5,
        "WS revival of retired code refused across machines via DevProxy",
        |s| matches!(s[0].state(), PartySessionState::Failed(_)),
    );
    assert_eq!(
        kicked_ws.state(),
        &PartySessionState::Failed(PartyFailure::Refused(PartyErrorCode::PartyNotFound))
    );
    assert_eq!(m_a.parties(), 0);
    drop(leader);

    // --- Part B: Existing party on higher-ID `m-b2` beats FreshRevival on lower-ID `m-a2` ---
    let probe_b2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let b2_int = probe_b2.local_addr().unwrap();
    drop(probe_b2);

    let m_seed2 = start_relay(&rt, "m-seed2", Siblings::Static(vec![b2_int.to_string()]));
    let (ex_code, ex_secret) = create_party_with_headers(m_seed2.addr, "").unwrap();
    let mut ex_member = ws_session(
        m_seed2.addr,
        PartySessionConfig::new(ex_code.clone(), "Host"),
    );
    pump_until(&mut [&mut ex_member], t0, 5, "ex_member connected", |s| {
        s[0].state() == &PartySessionState::Connected
    });

    // Lower-ID `m-a2` revives `ex_code` while `m-b2` is unreachable.
    let m_a2 = start_relay(&rt, "m-a2", Siblings::Static(vec![b2_int.to_string()]));
    m_a2.set_party_revival_recheck_ms(40);
    let ex_rev_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        ex_code.0,
        ex_secret.to_hex()
    );
    assert_eq!(
        http_req(
            m_a2.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            ex_rev_body.as_bytes()
        )
        .0,
        201
    );
    assert_eq!(m_a2.parties(), 1);

    // Higher-ID `m-b2` comes up and adopts the real Existing party from `m-seed2`.
    let m_b2 = start_relay_with_internal(
        &rt,
        "m-b2",
        &b2_int.to_string(),
        Siblings::Static(vec![m_a2.internal_addr.to_string()]),
    );
    m_seed2.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), m_seed2.drained())
            .await
            .expect("m-seed2 handed off to m-b2");
    });
    assert_eq!(m_b2.parties(), 1);

    // R3: Lower-ID `m-a2` (FreshRevival) yields to higher-ID `m-b2` (Existing)!
    wait_until(
        5,
        "lower-id m-a2 yields FreshRevival to higher-id m-b2 Existing party",
        || m_a2.parties() == 0,
    );
    assert_eq!(m_b2.parties(), 1);
    drop(ex_member);

    // --- Part C: Simultaneous FreshRevival on `m-a3` and `m-b3` still picks lower ID `m-a3` ---
    let probe_a3 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let a3_int = probe_a3.local_addr().unwrap();
    drop(probe_a3);

    let sim_secret = PartySecret([0x77; 16]);
    let sim_code = derive_party_code(&sim_secret);
    let sim_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        sim_code.0,
        sim_secret.to_hex()
    );

    // Higher-ID `m-b3` revives while `m-a3` is unreachable.
    let m_b3 = start_relay(&rt, "m-b3", Siblings::Static(vec![a3_int.to_string()]));
    m_b3.set_party_revival_recheck_ms(40);
    assert_eq!(
        http_req(
            m_b3.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            sim_body.as_bytes()
        )
        .0,
        201
    );
    assert_eq!(m_b3.parties(), 1);

    // Lower-ID `m-a3` starts WITHOUT `m-b3` knowing yet, revives independently (partitioned), then
    // `m-b3` probes `m-a3` and yields because both are FreshRevival and `"m-a3" < "m-b3"`.
    let m_a3 = start_relay_with_internal(&rt, "m-a3", &a3_int.to_string(), Siblings::None);
    assert_eq!(
        http_req(
            m_a3.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            sim_body.as_bytes()
        )
        .0,
        201
    );
    wait_until(
        5,
        "higher-id m-b3 yields FreshRevival to lower-id m-a3 FreshRevival",
        || m_b3.parties() == 0,
    );
    assert_eq!(m_a3.parties(), 1);

    // --- Part D: Drain adoption onto a Machine holding a stale FreshRevival of a retired code ---
    // `m-target` holds a stale FreshRevival of `old_code`; `m-b` drains and hands off the real
    // party (`new_code`, retired `old_code`) to `m-target`. `m-target` evicts the stale revival
    // without letting its async cleanup clobber `m-target`'s newly installed `RetiredAlias`!
    let m_target = start_relay(&rt, "m-target", Siblings::None);
    assert_eq!(
        http_req(
            m_target.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            revive_body.as_bytes()
        )
        .0,
        201
    );
    assert_eq!(m_target.parties(), 1);

    // Start a fresh donor holding the rotated party and drain it into `m-target`.
    let m_donor = start_relay(
        &rt,
        "m-donor",
        Siblings::Static(vec![m_target.internal_addr.to_string()]),
    );
    // Re-create a quick rotated party whose old code we also put as a stale revival on `m-target`.
    let (d_old, d_old_sec) = create_party_with_headers(m_donor.addr, "").unwrap();
    let mut dl = ws_session(m_donor.addr, PartySessionConfig::new(d_old.clone(), "L"));
    pump_until(&mut [&mut dl], t0, 5, "donor leader", |s| {
        s[0].state() == &PartySessionState::Connected && s[0].is_leader()
    });
    let mut dt = ws_session(m_donor.addr, PartySessionConfig::new(d_old.clone(), "T"));
    pump_until(&mut [&mut dl, &mut dt], t0, 5, "donor target", |s| {
        s[1].state() == &PartySessionState::Connected
    });
    let dt_id = dt.member_id().unwrap();
    dl.kick(dt_id).unwrap();
    pump_until(&mut [&mut dl, &mut dt], t0, 5, "donor rotated", |s| {
        s[1].state() == &PartySessionState::Kicked && s[0].code() != &d_old
    });
    // Plant stale FreshRevival of `d_old` on `m-target`.
    let d_old_body = format!(
        "{{\"party\":\"{}\",\"secret\":\"{}\"}}",
        d_old.0,
        d_old_sec.to_hex()
    );
    assert_eq!(
        http_req(
            m_target.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            d_old_body.as_bytes()
        )
        .0,
        201
    );
    assert_eq!(m_target.parties(), 2);

    // Drain `m-donor` -> hands off real party to `m-target`, evicting stale `d_old` revival!
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    assert_eq!(m_target.party_active_counts(loopback).0, 2);
    m_donor.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), m_donor.drained())
            .await
            .expect("m-donor handed off to m-target");
    });
    // Evicted stale revival task exits and releases its SlotGuard (2 -> 1), while `m_target` still
    // hosts 2 parties (the unrelated `old_code` revival + the adopted rotated party)!
    wait_until(
        5,
        "stale revival evicted and released SlotGuard after adopt",
        || m_target.parties() == 2 && m_target.party_active_counts(loopback).0 == 1,
    );
    // Give the evicted stale task extra settle time and confirm it did NOT clobber `d_old`!
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        http_req(
            m_target.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            d_old_body.as_bytes()
        )
        .0,
        403,
        "adopted party's retired alias must remain intact after stale revival exits"
    );
    drop(dl);
}

// ---------------------------------------------------------------------------------------------
// 4. Un-welcomed slowloris keep-alive hard retirement bound + pre-hello Ping flood instant close

#[test]
fn slowloris_chained_unwelcomed_sockets_cannot_prevent_retirement_and_ping_flood_closes_fast() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-slowloris", Siblings::None);
    relay.set_party_unjoined_ttl_ms(150);
    relay.set_party_hello_timeout_ms(150);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 100,
        auth_failures_per_window: 50,
    });
    relay.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 16,
        parties_per_v6_64: 8,
        parties_per_v6_56: 16,
        sockets_per_v4: 96,
        sockets_per_v6_64: 32,
        sockets_per_v6_56: 64,
    });

    let (code, _) = create_party_with_headers(relay.addr, "").unwrap();
    let path = format!("/ws/party?party={}", code.0);

    // Keep chaining fresh silent un-welcomed WebSockets every 60 ms so `host.connections()` never
    // drops to 0. Hard retirement bound (`unjoined_ttl + hello_timeout` = 300 ms) MUST still retire
    // the unjoined party and close the lingering sockets!
    let start = Instant::now();
    let mut held = Vec::new();
    while relay.parties() > 0 && start.elapsed() < Duration::from_secs(3) {
        if let (101, sock) = raw_ws_upgrade(relay.addr, &path, "") {
            held.push(sock);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    assert_eq!(
        relay.parties(),
        0,
        "chained un-welcomed slowloris sockets must NOT keep unjoined party alive past hard TTL"
    );
    drop(held);
    wait_until(3, "all slots released after slowloris retirement", || {
        relay.party_active_counts(IpAddr::V4(Ipv4Addr::LOCALHOST)) == (0, 0)
    });

    // Pre-hello Ping flood (40 Ping frames without Hello) closes immediately even when
    // `hello_timeout_ms` is 10 s! Test BOTH live party path AND unknown party path.
    let relay_ping = start_relay(&rt, "m-pingflood", Siblings::None);
    relay_ping.set_party_hello_timeout_ms(10_000);
    let (live_code, _) = create_party_with_headers(relay_ping.addr, "").unwrap();

    for target_path in [
        format!("/ws/party?party={}", live_code.0),
        "/ws/party?party=ZZZZZ23456789".to_string(),
    ] {
        let (st, mut tcp) = raw_ws_upgrade(relay_ping.addr, &target_path, "");
        assert_eq!(st, 101);
        tcp.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        // RFC 6455 masked empty Ping frame.
        let ping_frame = [0x89u8, 0x80, 0x12, 0x34, 0x56, 0x78];
        let t_start = Instant::now();
        let mut saw_close = false;
        let mut buf = [0u8; 256];
        for _ in 0..45 {
            if tcp.write_all(&ping_frame).is_err() {
                saw_close = true;
                break;
            }
            match tcp.read(&mut buf) {
                Ok(0) => {
                    saw_close = true;
                    break;
                }
                Ok(n) if buf[..n].contains(&0x88) => {
                    saw_close = true;
                    break;
                }
                _ => {}
            }
        }
        if !saw_close {
            while t_start.elapsed() < Duration::from_secs(2) {
                match tcp.read(&mut buf) {
                    Ok(0) => {
                        saw_close = true;
                        break;
                    }
                    Ok(n) if buf[..n].contains(&0x88) => {
                        saw_close = true;
                        break;
                    }
                    _ => {}
                }
            }
        }
        assert!(
            saw_close && t_start.elapsed() < Duration::from_secs(2),
            "pre-hello Ping flood on {target_path} must close immediately (elapsed {:?})",
            t_start.elapsed()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// 5. Client IP extraction hardening: ignore XFF, rightmost Fly-Client-IP, IPv4-mapped IPv6

#[test]
fn client_ip_extraction_ignores_xff_takes_rightmost_fly_ip_and_canonicalizes_v4_mapped_v6() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-ip-hard", Siblings::None);
    relay.set_trust_fly_client_ip(true);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 1,
        connect_per_window: 50,
        auth_failures_per_window: 50,
    });

    // 1) X-Forwarded-For is NEVER trusted even when `trust_fly_client_ip = true`.
    assert!(create_party_with_headers(relay.addr, "X-Forwarded-For: 198.51.100.1\r\n").is_ok());
    assert_eq!(
        create_party_with_headers(relay.addr, "X-Forwarded-For: 198.51.100.2\r\n"),
        Err(429)
    );

    // 2) Multiple Fly-Client-IP headers: rightmost wins (client-prepended spoof ignored).
    assert!(
        create_party_with_headers(
            relay.addr,
            "Fly-Client-IP: 198.51.100.10\r\nFly-Client-IP: 203.0.113.50\r\n",
        )
        .is_ok()
    );
    assert_eq!(
        create_party_with_headers(
            relay.addr,
            "Fly-Client-IP: 198.51.100.11\r\nFly-Client-IP: 203.0.113.50\r\n",
        ),
        Err(429)
    );

    // 3) IPv4-mapped IPv6 (`::ffff:203.0.113.50`) shares the exact IPv4 bucket (`203.0.113.50`),
    // while a distinct IPv4-mapped IPv6 (`::ffff:203.0.113.51`) gets its own bucket!
    assert_eq!(
        create_party_with_headers(relay.addr, "Fly-Client-IP: ::ffff:203.0.113.50\r\n"),
        Err(429)
    );
    assert!(
        create_party_with_headers(relay.addr, "Fly-Client-IP: ::ffff:203.0.113.51\r\n").is_ok()
    );
}

// ---------------------------------------------------------------------------------------------
// Helpers for M1 / R3 / slowloris / L1 adversarial tests

/// Fake sibling internal listener: counts accepted TCP connections and replies 404 to all probes.
fn fake_sibling() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            counter.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut buf = [0u8; 1024];
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            });
        }
    });
    (addr, hits)
}

fn revive_pair(seed: u32) -> (PartyCode, PartySecret, String) {
    let mut bytes = [0x5au8; 16];
    bytes[..4].copy_from_slice(&seed.to_be_bytes());
    let secret = PartySecret(bytes);
    let code = derive_party_code(&secret);
    let body = format!(r#"{{"party":"{}","secret":"{}"}}"#, code.0, secret.to_hex());
    (code, secret, body)
}

/// Writes one RFC 6455 client-to-server masked Binary WebSocket frame.
fn write_masked_ws_binary(tcp: &mut TcpStream, payload: &[u8]) {
    let mask = [0x11u8, 0x22, 0x33, 0x44];
    let mut frame = Vec::with_capacity(payload.len() + 8);
    frame.push(0x82); // FIN | Binary
    if payload.len() < 126 {
        frame.push(0x80 | (payload.len() as u8));
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    tcp.write_all(&frame).unwrap();
}

/// Reads the first unmasked server-to-client Binary WebSocket frame (or `None` on close/EOF).
fn read_first_ws_server_msg(tcp: &mut TcpStream) -> Option<PartyServerMsg> {
    tcp.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 512];
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if buf.len() >= 2 {
            let opcode = buf[0] & 0x0f;
            let len_byte = buf[1] & 0x7f;
            let (hdr_len, payload_len) = if len_byte < 126 {
                (2usize, len_byte as usize)
            } else if len_byte == 126 && buf.len() >= 4 {
                (4usize, u16::from_be_bytes([buf[2], buf[3]]) as usize)
            } else {
                (usize::MAX, 0)
            };
            if hdr_len != usize::MAX && buf.len() >= hdr_len + payload_len {
                if opcode == 0x8 {
                    return None;
                }
                if opcode == 0x2 {
                    return decode_party_server(&buf[hdr_len..hdr_len + payload_len]).ok();
                }
                buf.drain(..hdr_len + payload_len);
                continue;
            }
        }
        match tcp.read(&mut tmp) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// 6. M1: Rate-limited & cap-limited revive requests never amplify sibling `/internal/owns` probes

#[test]
fn m1_rate_limited_revive_does_not_amplify_sibling_probes() {
    let rt = runtime();

    // Part A: Create-rate gate runs BEFORE `find_other` on `POST /api/parties/revive` (plain AND
    // with spoofed `fly-replay-src`).
    let (sib_a, hits_a) = fake_sibling();
    let relay_a = start_relay(&rt, "m-amp-a", Siblings::Static(vec![sib_a.to_string()]));
    relay_a.set_party_revival_recheck_ms(60_000);

    let default_creates = PartyRateLimits::default().create_per_window;
    let mut ok_count = 0u32;
    let mut limited_count = 0u32;
    for i in 0..60u32 {
        let (_, _, body) = revive_pair(i);
        let (st, _, _) = http_req(
            relay_a.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            body.as_bytes(),
        );
        match st {
            201 => ok_count += 1,
            429 => limited_count += 1,
            other => panic!("unexpected revive status {other}"),
        }
    }
    assert_eq!(ok_count, default_creates);
    assert_eq!(limited_count, 60 - default_creates);
    assert_eq!(relay_a.parties(), default_creates as usize);
    let probes_after_first_burst = hits_a.load(Ordering::SeqCst);
    assert!(
        probes_after_first_burst <= (default_creates as usize) * 2,
        "expected at most 2 probes per allowed revival, got {probes_after_first_burst}"
    );

    // Exhausted create budget: 60 plain + 60 spoofed `fly-replay-src` revives MUST emit ZERO
    // additional sibling `/internal/owns` probes!
    for i in 1000..1060u32 {
        let (_, _, body) = revive_pair(i);
        let (st, _, _) = http_req(
            relay_a.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            body.as_bytes(),
        );
        assert_eq!(st, 429);
    }
    for i in 2000..2060u32 {
        let (_, _, body) = revive_pair(i);
        let (st, _, _) = http_req(
            relay_a.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\nfly-replay-src: instance=x\r\n",
            body.as_bytes(),
        );
        assert_eq!(st, 429);
    }
    assert_eq!(
        hits_a.load(Ordering::SeqCst),
        probes_after_first_burst,
        "rate-limited HTTP revives must NOT probe siblings"
    );

    // Part B & C: Concurrent-party cap gate runs BEFORE `find_other` on BOTH HTTP revive AND WS
    // cold-revive paths.
    let (sib_b, hits_b) = fake_sibling();
    let relay_b = start_relay(&rt, "m-amp-b", Siblings::Static(vec![sib_b.to_string()]));
    relay_b.set_party_revival_recheck_ms(60_000);
    relay_b.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 100,
        connect_per_window: 100,
        auth_failures_per_window: 50,
    });
    relay_b.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 2,
        parties_per_v6_64: 2,
        parties_per_v6_56: 4,
        sockets_per_v4: 16,
        sockets_per_v6_64: 16,
        sockets_per_v6_56: 32,
    });
    for i in 3000..3002u32 {
        let (_, _, body) = revive_pair(i);
        let (st, _, _) = http_req(
            relay_b.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            body.as_bytes(),
        );
        assert_eq!(st, 201);
    }
    assert_eq!(relay_b.parties(), 2);
    let probes_at_party_cap = hits_b.load(Ordering::SeqCst);

    // 20 HTTP revives past concurrent party cap -> 429 with ZERO sibling probes.
    for i in 3010..3030u32 {
        let (_, _, body) = revive_pair(i);
        let (st, _, _) = http_req(
            relay_b.addr,
            "POST",
            "/api/parties/revive",
            "Content-Type: application/json\r\n",
            body.as_bytes(),
        );
        assert_eq!(st, 429);
    }
    assert_eq!(
        hits_b.load(Ordering::SeqCst),
        probes_at_party_cap,
        "concurrent-cap-limited HTTP revives must NOT probe siblings"
    );

    // WS cold-revive with spoofed `fly-replay-src` (skipping pre-upgrade probe) + valid revival
    // proof -> `PartyErrorCode::RateLimited` with ZERO sibling probes!
    let (ws_code, ws_secret, _) = revive_pair(4000);
    let (ws_st, mut ws_tcp) = raw_ws_upgrade(
        relay_b.addr,
        &format!("/ws/party?party={}", ws_code.0),
        "fly-replay-src: instance=x\r\n",
    );
    assert_eq!(ws_st, 101);
    let hello = encode(&PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: ws_code,
        token: None,
        secret: Some(ws_secret),
        name: "WsAmp".into(),
    });
    write_masked_ws_binary(&mut ws_tcp, &hello);
    assert_eq!(
        read_first_ws_server_msg(&mut ws_tcp),
        Some(PartyServerMsg::Error {
            code: PartyErrorCode::RateLimited
        })
    );
    drop(ws_tcp);
    assert_eq!(
        hits_b.load(Ordering::SeqCst),
        probes_at_party_cap,
        "concurrent-cap-limited WS cold revivals must NOT probe siblings"
    );

    // Part D: Pre-upgrade concurrent socket cap runs BEFORE `find_other` on `GET /ws/party`.
    let (sib_c, hits_c) = fake_sibling();
    let relay_c = start_relay(&rt, "m-amp-c", Siblings::Static(vec![sib_c.to_string()]));
    relay_c.set_party_concurrent_limits(PartyConcurrentLimits {
        parties_per_v4: 16,
        parties_per_v6_64: 8,
        parties_per_v6_56: 16,
        sockets_per_v4: 1,
        sockets_per_v6_64: 1,
        sockets_per_v6_56: 2,
    });
    let (live_code, _) = create_party_with_headers(relay_c.addr, "").unwrap();
    let (s1, held_sock) = raw_ws_upgrade(
        relay_c.addr,
        &format!("/ws/party?party={}", live_code.0),
        "",
    );
    assert_eq!(s1, 101);
    let probes_at_sock_cap = hits_c.load(Ordering::SeqCst);
    for _ in 0..10 {
        let (st, _) = raw_ws_upgrade(relay_c.addr, "/ws/party?party=ZZZZZ23456789", "");
        assert_eq!(st, 429);
    }
    assert_eq!(
        hits_c.load(Ordering::SeqCst),
        probes_at_sock_cap,
        "socket-cap-limited WS upgrades must NOT probe siblings"
    );
    drop(held_sock);
}

// ---------------------------------------------------------------------------------------------
// 7. R3: Spoofed `fly-replay-src` header cannot duplicate an Existing party onto a lower-ID Machine

#[test]
fn r3_spoofed_replay_header_cannot_duplicate_existing_party() {
    let rt = runtime();
    let m_z = start_relay(&rt, "m-z", Siblings::None);
    let m_a = start_relay(
        &rt,
        "m-a",
        Siblings::Static(vec![m_z.internal_addr.to_string()]),
    );
    let (code, secret) = create_party_with_headers(m_z.addr, "").unwrap();
    let t0 = Instant::now();
    let mut leader = ws_session(m_z.addr, PartySessionConfig::new(code.clone(), "Leader"));
    pump_until(&mut [&mut leader], t0, 5, "leader connected", |s| {
        s[0].state() == &PartySessionState::Connected
    });

    let body = format!(r#"{{"party":"{}","secret":"{}"}}"#, code.0, secret.to_hex());
    let (st_plain, head_plain, _) = http_req(
        m_a.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\n",
        body.as_bytes(),
    );
    let replay_hdr = head_plain
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("fly-replay:"))
        .unwrap_or("")
        .to_string();
    assert_eq!(st_plain, 409);
    assert!(
        replay_hdr.contains("instance=m-z"),
        "expected fly-replay to m-z, got {replay_hdr:?}"
    );

    // Spoofed `fly-replay-src` on HTTP revive -> 409 Conflict without creating a duplicate.
    let (st_spoof, _, _) = http_req(
        m_a.addr,
        "POST",
        "/api/parties/revive",
        "Content-Type: application/json\r\nfly-replay-src: instance=x\r\n",
        body.as_bytes(),
    );
    assert_eq!(st_spoof, 409);
    assert_eq!(m_a.parties(), 0);
    assert_eq!(m_z.parties(), 1);

    // Spoofed `fly-replay-src` on WS upgrade + valid cold-revive Hello -> `m_a` probes `m_z` via
    // `find_other`, closes cleanly without duplicating, and releases all RAII slots.
    let (st_ws, mut ws_tcp) = raw_ws_upgrade(
        m_a.addr,
        &format!("/ws/party?party={}", code.0),
        "fly-replay-src: instance=x\r\n",
    );
    assert_eq!(st_ws, 101);
    let hello = encode(&PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: code.clone(),
        token: None,
        secret: Some(secret),
        name: "Spoofer".into(),
    });
    write_masked_ws_binary(&mut ws_tcp, &hello);
    // Server must close cleanly (None) instead of welcoming on a duplicate party.
    assert_eq!(read_first_ws_server_msg(&mut ws_tcp), None);
    drop(ws_tcp);

    wait_until(3, "m_a releases all slots after spoofed WS close", || {
        m_a.party_active_counts(IpAddr::V4(Ipv4Addr::LOCALHOST)) == (0, 0)
    });
    assert_eq!(m_a.parties(), 0);
    assert_eq!(m_z.parties(), 1);
    drop(leader);
}

// ---------------------------------------------------------------------------------------------
// 8. Slowloris: joined-then-empty party retires under chained silent sockets (while allowing rejoin)

#[test]
fn slowloris_joined_then_empty_party_retires_under_chained_silent_sockets() {
    let rt = runtime();
    let relay = start_relay(&rt, "m-slowloris-idle", Siblings::None);
    relay.set_party_idle_ttl_ms(400);
    relay.set_party_unjoined_ttl_ms(5_000);
    relay.set_party_hello_timeout_ms(200);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 500,
        auth_failures_per_window: 500,
    });

    let (code, _secret) = create_party_with_headers(relay.addr, "").unwrap();
    let path = format!("/ws/party?party={}", code.0);
    let t0 = Instant::now();
    let mut leader = ws_session(relay.addr, PartySessionConfig::new(code.clone(), "Leader"));
    pump_until(&mut [&mut leader], t0, 5, "leader connected", |s| {
        s[0].state() == &PartySessionState::Connected
    });
    let token = leader.token().cloned();
    drop(leader);

    let left_at = Instant::now();
    let mut held = Vec::new();
    // Phase 1: chain silent un-welcomed sockets for 250 ms (< idle_ttl), then a real member
    // reconnects cleanly and resets the idle timer.
    while left_at.elapsed() < Duration::from_millis(250) {
        if let (101, s) = raw_ws_upgrade(relay.addr, &path, "") {
            held.push(s);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let mut cfg = PartySessionConfig::new(code.clone(), "Leader");
    cfg.token = token;
    let mut back = ws_session(relay.addr, cfg);
    pump_until(
        &mut [&mut back],
        t0,
        5,
        "member reconnects under chained silent sockets",
        |s| s[0].state() == &PartySessionState::Connected,
    );
    assert_eq!(back.party().map(|p| p.members.len()), Some(1));
    drop(back);

    // Phase 2: chain silent un-welcomed sockets after member leaves again -> party MUST retire
    // within `idle_ttl (400 ms) + hello_timeout (200 ms)` + scheduling slack.
    let left2 = Instant::now();
    while relay.parties() > 0 && left2.elapsed() < Duration::from_secs(5) {
        if let (101, s) = raw_ws_upgrade(relay.addr, &path, "") {
            held.push(s);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let retired_after = left2.elapsed();
    assert_eq!(relay.parties(), 0);
    assert!(
        retired_after < Duration::from_millis(1500),
        "joined-then-empty party took too long to retire under silent socket chain: {retired_after:?}"
    );
    drop(held);
    wait_until(
        3,
        "all slots released after joined-then-empty slowloris retirement",
        || relay.party_active_counts(IpAddr::V4(Ipv4Addr::LOCALHOST)) == (0, 0),
    );
}

// ---------------------------------------------------------------------------------------------
// 9. L1: Single IPv6 `/64` hitting auth-failure block never blocks unrelated `/64`s in its `/56`

#[test]
fn l1_single_ipv6_64_auth_failures_do_not_block_neighbour_64_in_same_56() {
    // Part A: Limiter-level verification matching default limits (`10` per /64, `20` per /56).
    let lim = PartyLimiter::new(PartyRateLimits::default());
    let attacker = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0101, 0, 0, 0, 1));
    let second_64 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0102, 0, 0, 0, 1));
    let neighbour = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x01fe, 0, 0, 0, 1));
    let other56 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0201, 0, 0, 0, 1));

    for _ in 0..60u32 {
        lim.record_auth_failure(attacker);
        assert!(
            !lim.is_auth_blocked(neighbour),
            "one /64 must not block its neighbour /64 in the same /56"
        );
    }
    assert!(lim.is_auth_blocked(attacker));
    assert!(!lim.is_auth_blocked(other56));

    // Connects and creates from one `/64` also leave neighbour `/64`s unblocked.
    let mut connects_ok = 0u32;
    while lim.allow_connect(attacker) {
        connects_ok += 1;
    }
    assert_eq!(connects_ok, PartyRateLimits::default().connect_per_window);
    assert!(lim.allow_connect(neighbour));

    let mut creates_ok = 0u32;
    while lim.allow_create(attacker) {
        creates_ok += 1;
    }
    assert_eq!(creates_ok, PartyRateLimits::default().create_per_window);
    assert!(lim.allow_create(neighbour));

    // Two distinct `/64`s in the same `/56` hitting their auth limits DO enforce the `/56` ceiling.
    for _ in 0..PartyRateLimits::default().auth_failures_per_window {
        lim.record_auth_failure(second_64);
    }
    assert!(lim.is_auth_blocked(neighbour));
    assert!(!lim.is_auth_blocked(other56));

    // Part B: End-to-end HTTP `/api/parties/revive` check via `Fly-Client-IP`.
    let rt = runtime();
    let relay = start_relay(&rt, "m-l1-v6", Siblings::None);
    relay.set_trust_fly_client_ip(true);
    relay.set_party_rate_limits(PartyRateLimits {
        window: Duration::from_secs(60),
        create_per_window: 50,
        connect_per_window: 50,
        auth_failures_per_window: 3, // `/56` aggregate ceiling = 6
    });

    let hdr_att = "Content-Type: application/json\r\nFly-Client-IP: 2001:db8:bbbb:0101::1\r\n";
    let hdr_s2 = "Content-Type: application/json\r\nFly-Client-IP: 2001:db8:bbbb:0102::1\r\n";
    let hdr_nbr = "Content-Type: application/json\r\nFly-Client-IP: 2001:db8:bbbb:01fe::1\r\n";
    let hdr_o56 = "Content-Type: application/json\r\nFly-Client-IP: 2001:db8:bbbb:0201::1\r\n";

    // Attacker `/64` triggers 10 bad revivals -> 3x 400, then 7x 429.
    for i in 0..10 {
        let (st, _, _) = http_req(relay.addr, "POST", "/api/parties/revive", hdr_att, b"{}");
        assert_eq!(st, if i < 3 { 400 } else { 429 });
    }
    // Unrelated neighbour `/64` in the SAME `/56` is NOT blocked (can revive a valid party)!
    let (_, _, valid_body) = revive_pair(9001);
    let (st_nbr_ok, _, _) = http_req(
        relay.addr,
        "POST",
        "/api/parties/revive",
        hdr_nbr,
        valid_body.as_bytes(),
    );
    assert_eq!(st_nbr_ok, 201);

    // Second `/64` in the SAME `/56` burns its 3 auth failures -> `/56` hits 6/6 -> neighbour `/64`
    // is now blocked with 429, while a different `/56` still gets 400 (not auth-blocked)!
    for _ in 0..3 {
        let (st, _, _) = http_req(relay.addr, "POST", "/api/parties/revive", hdr_s2, b"{}");
        assert_eq!(st, 400);
    }
    let (st_nbr_blocked, _, _) =
        http_req(relay.addr, "POST", "/api/parties/revive", hdr_nbr, b"{}");
    assert_eq!(st_nbr_blocked, 429);
    let (st_o56, _, _) = http_req(relay.addr, "POST", "/api/parties/revive", hdr_o56, b"{}");
    assert_eq!(st_o56, 400);
}

//! Integration test for bounded party sockets and timely release of unresponsive readers.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use proto::{
    PARTY_PROTO_VERSION, PartyClientMsg, PartyCode, PartyServerMsg, Presence, decode_party_server,
    encode,
};
use relay::parties::{PartyConcurrentLimits, PartyRateLimits};
use relay::siblings::Siblings;
use relay::{Config, Relay};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-party-bounds-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn create_party(addr: SocketAddr, client_ip: &str) -> PartyCode {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "POST /api/parties HTTP/1.1\r\nHost: {addr}\r\nFly-Client-IP: {client_ip}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let body = &buf[end + 4..];
    let (code, _) = relay::parties::parse_revive_json(body).expect("party JSON");
    code
}

fn raw_ws_upgrade_on(
    mut tcp: TcpStream,
    addr: SocketAddr,
    path: &str,
    client_ip: &str,
) -> (u16, TcpStream, Vec<u8>) {
    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nFly-Client-IP: {client_ip}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    tcp.write_all(req.as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 256];
    let deadline = Instant::now() + Duration::from_secs(5);
    let end = loop {
        if let Some(pos) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        assert!(Instant::now() < deadline, "WS upgrade timed out");
        let n = tcp.read(&mut b).unwrap();
        assert!(n > 0, "EOF before HTTP response head");
        head.extend_from_slice(&b[..n]);
    };
    let text = String::from_utf8_lossy(&head[..end]);
    let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
    let leftover = head[end + 4..].to_vec();
    (status, tcp, leftover)
}

fn ws_binary_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x82);
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | (len as u8));
    } else {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    }
    let mask = [0x11, 0x22, 0x33, 0x44];
    out.extend_from_slice(&mask);
    for (i, &byte) in payload.iter().enumerate() {
        out.push(byte ^ mask[i & 3]);
    }
    out
}

fn read_ws_frame(tcp: &mut TcpStream, buf: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    let mut tmp = [0u8; 1024];
    loop {
        if buf.len() >= 2 {
            let opcode = buf[0] & 0x0F;
            let len7 = buf[1] & 0x7F;
            let (header_len, payload_len) = if len7 < 126 {
                (2, len7 as usize)
            } else if len7 == 126 {
                if buf.len() < 4 {
                    let n = tcp.read(&mut tmp).ok()?;
                    if n == 0 {
                        return None;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    continue;
                }
                (4, u16::from_be_bytes([buf[2], buf[3]]) as usize)
            } else {
                return None;
            };
            if buf.len() >= header_len + payload_len {
                let payload = buf[header_len..header_len + payload_len].to_vec();
                buf.drain(..header_len + payload_len);
                return Some((opcode, payload));
            }
        }
        let n = tcp.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

fn connect_with_small_recv_buf(rt: &tokio::runtime::Runtime, addr: SocketAddr) -> TcpStream {
    rt.block_on(async {
        let sock = tokio::net::TcpSocket::new_v4().unwrap();
        let _ = sock.set_recv_buffer_size(4096);
        let stream = sock.connect(addr).await.unwrap();
        let std_stream = stream.into_std().unwrap();
        std_stream.set_nonblocking(false).unwrap();
        std_stream
    })
}

fn send_hello(tcp: &mut TcpStream, code: &PartyCode, name: &str) {
    let hello = encode(&PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: code.clone(),
        token: None,
        secret: None,
        name: name.into(),
    });
    tcp.write_all(&ws_binary_frame(&hello)).unwrap();
}

#[test]
fn party_member_who_stops_reading_is_closed_and_frees_slot() {
    let rt = runtime();
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("paused-reader"),
            machine_id: "m-party-bounds".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    relay.set_trust_fly_client_ip(true);
    relay.set_party_rate_limits(PartyRateLimits {
        create_per_window: 100,
        connect_per_window: 100,
        ..PartyRateLimits::default()
    });
    relay.set_party_concurrent_limits(PartyConcurrentLimits {
        sockets_per_v4: 1,
        ..PartyConcurrentLimits::default()
    });

    let addr = relay.addr;
    let ip_a = "192.0.2.1";
    let ip_b = "192.0.2.2";
    let ip_b_addr: IpAddr = ip_b.parse().unwrap();

    let code = create_party(addr, ip_a);
    let path = format!("/ws/party?party={}", code.0);

    // Member A joins and stays active reading updates.
    let (status_a, mut tcp_a, mut buf_a) =
        raw_ws_upgrade_on(TcpStream::connect(addr).unwrap(), addr, &path, ip_a);
    assert_eq!(status_a, 101);
    send_hello(&mut tcp_a, &code, "Ada");
    loop {
        let (op, payload) = read_ws_frame(&mut tcp_a, &mut buf_a).expect("welcome for A");
        if op == 2
            && matches!(
                decode_party_server(&payload),
                Ok(PartyServerMsg::Welcome { .. })
            )
        {
            break;
        }
    }

    // Add 6 more members with full-length UTF-8 names so each PartyState broadcast is ~450 bytes.
    for idx in 0..6u8 {
        let ip = format!("192.0.2.{}", 10 + idx);
        let (status, mut tcp, mut buf) =
            raw_ws_upgrade_on(TcpStream::connect(addr).unwrap(), addr, &path, &ip);
        assert_eq!(status, 101);
        let ch = char::from_u32(0x03B1 + u32::from(idx)).unwrap();
        let name: String = std::iter::repeat_n(ch, 16).collect();
        send_hello(&mut tcp, &code, &name);
        loop {
            let (op, payload) = read_ws_frame(&mut tcp, &mut buf).expect("welcome for filler");
            if op == 2
                && matches!(
                    decode_party_server(&payload),
                    Ok(PartyServerMsg::Welcome { .. })
                )
            {
                break;
            }
        }
        // Drop the socket; the member stays in the party roster (with Presence::Away) so
        // every PartyState broadcast carries all 8 member records.
    }

    // Member B joins over a small-buffer TCP stream, reads Welcome, then stops reading.
    let tcp_b_raw = connect_with_small_recv_buf(&rt, addr);
    let (status_b, mut tcp_b, mut buf_b) = raw_ws_upgrade_on(tcp_b_raw, addr, &path, ip_b);
    assert_eq!(status_b, 101);
    send_hello(&mut tcp_b, &code, "Bo");
    loop {
        let (op, payload) = read_ws_frame(&mut tcp_b, &mut buf_b).expect("welcome for B");
        if op == 2
            && matches!(
                decode_party_server(&payload),
                Ok(PartyServerMsg::Welcome { .. })
            )
        {
            break;
        }
    }
    assert_eq!(relay.party_active_counts(ip_b_addr).1, 1);

    // While B occupies its slot, a second socket from ip_b is refused (429).
    let (busy_status, _busy_tcp, _) =
        raw_ws_upgrade_on(TcpStream::connect(addr).unwrap(), addr, &path, ip_b);
    assert_eq!(busy_status, 429);

    // B stops reading from tcp_b completely while Member A broadcasts PartyState updates
    // and B keeps sending Ping frames so silence grace does not fire before outbound bounds.
    tcp_b.set_nonblocking(true).unwrap();
    tcp_a.set_nonblocking(true).unwrap();
    let names = [
        ws_binary_frame(&encode(&PartyClientMsg::SetName("αααααααααααααααα".into()))),
        ws_binary_frame(&encode(&PartyClientMsg::SetName("ββββββββββββββββ".into()))),
    ];
    let ping = ws_binary_frame(&encode(&PartyClientMsg::Ping));

    let drain_a = |tcp_a: &mut TcpStream, buf_a: &mut Vec<u8>| -> bool {
        let mut bo_away = false;
        let mut tmp = [0u8; 16384];
        loop {
            match tcp_a.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf_a.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
        }
        while buf_a.len() >= 2 {
            let opcode = buf_a[0] & 0x0F;
            let len7 = buf_a[1] & 0x7F;
            let (hlen, plen) = if len7 < 126 {
                (2, len7 as usize)
            } else if len7 == 126 && buf_a.len() >= 4 {
                (4, u16::from_be_bytes([buf_a[2], buf_a[3]]) as usize)
            } else {
                break;
            };
            if buf_a.len() < hlen + plen {
                break;
            }
            let payload = buf_a[hlen..hlen + plen].to_vec();
            buf_a.drain(..hlen + plen);
            if opcode == 2
                && let Ok(PartyServerMsg::State(state)) = decode_party_server(&payload)
                && state
                    .members
                    .iter()
                    .any(|m| m.name == "Bo" && m.presence == Presence::Away)
            {
                bo_away = true;
            }
        }
        bo_away
    };

    let deadline = Instant::now() + Duration::from_secs(18);
    let mut bo_away = false;
    let mut round = 0usize;
    while Instant::now() < deadline {
        if !bo_away {
            // Pace writes below the queue depth so frames drain into the kernel send buffer
            // until the paused peer's TCP window stops writes completely.
            for j in 0..4 {
                let _ = tcp_a.write_all(&names[(round + j) & 1]);
            }
            if round.is_multiple_of(5) {
                let _ = tcp_b.write_all(&ping);
            }
            relay.advance_party_for_test(250);
            round += 1;
        }
        if drain_a(&mut tcp_a, &mut buf_a) {
            bo_away = true;
        }
        if relay.party_active_counts(ip_b_addr).1 == 0 && bo_away {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(
        relay.party_active_counts(ip_b_addr).1,
        0,
        "paused party reader's socket slot must be freed after the timeout"
    );
    assert!(
        bo_away,
        "party must observe the paused reader as gone once closed"
    );

    // A replacement connection from ip_b can now take the freed place immediately.
    let (rejoin_status, _tcp_c, _) =
        raw_ws_upgrade_on(TcpStream::connect(addr).unwrap(), addr, &path, ip_b);
    assert_eq!(
        rejoin_status, 101,
        "freed slot should accept a new connection"
    );
}

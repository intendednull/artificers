//! A room waiting for handoff space on either side stays on exactly one server.
use proto::*;
use relay::siblings::Siblings;
use relay::{Config, Relay};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

fn start(rt: &tokio::runtime::Runtime, id: &str, siblings: Siblings) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: std::env::temp_dir().join("handoff-wait-empty"),
        machine_id: id.into(),
        siblings,
        max_rooms: 300,
    }))
    .unwrap()
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn room(code: &str, seed: u8, mib: usize) -> Vec<u8> {
    let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
    let hello = ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: RoomCode(code.into()),
        role: Role::Player,
        name: "Ada".into(),
        token: None,
        resume_seq: None,
    };
    r.handle(0, ConnId(1), hello, [seed.wrapping_add(1); 16]);
    for i in 0..mib {
        let mut bytes = vec![seed ^ i as u8; 1 << 20];
        bytes[..2].copy_from_slice(&[seed, i as u8]);
        let msg = ClientMsg::Blob {
            hash: BlobHash::of(&bytes),
            offset: 0,
            bytes,
        };
        r.handle(0, ConnId(1), msg, [2; 16]);
    }
    r.export(0)
}

fn head(to: SocketAddr, code: &str, extra: &str) -> TcpStream {
    let mut s = TcpStream::connect(to).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    write!(
        s,
        "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {to}\r\nConnection: close\r\n{extra}\r\n"
    )
    .unwrap();
    s
}

fn status(mut s: TcpStream) -> u16 {
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out);
    text.split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

fn put(to: SocketAddr, code: &str, body: &[u8]) -> u16 {
    let mut s = head(to, code, &format!("Content-Length: {}\r\n", body.len()));
    s.write_all(body).unwrap();
    status(s)
}

/// Two real servers. The receiving one is busy with senders that stopped halfway.
#[test]
fn a_room_that_waits_for_the_receiver_exists_somewhere() {
    let rt = runtime();
    let rx = start(&rt, "m-new", Siblings::None);
    let tx = start(
        &rt,
        "m-old",
        Siblings::Static(vec![rx.internal_addr.to_string()]),
    );
    assert_eq!(put(tx.internal_addr, "KEEP01", &room("KEEP01", 1, 8)), 200);
    let mut incomplete = vec![];
    for i in 0..8 {
        let mut s = head(
            rx.internal_addr,
            &format!("PART{i:02}"),
            "Content-Length: 8388608\r\n",
        );
        s.write_all(&[7; 4096]).unwrap();
        incomplete.push(s);
    }
    std::thread::sleep(Duration::from_millis(200));
    tx.drain();
    let begin = Instant::now();
    let mut nowhere = None;
    let mut duplicated = false;
    while begin.elapsed() < Duration::from_secs(20) {
        let (old, new) = (tx.rooms().0, rx.rooms().0);
        if old + new == 0 && nowhere.is_none() {
            nowhere = Some(begin.elapsed());
        }
        if old + new > 1 {
            duplicated = true;
        }
        if old == 0 && new == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!(
        "WAIT old={} new={} nowhere_since={nowhere:?} duplicated={duplicated} after={:?}",
        tx.rooms().0,
        rx.rooms().0,
        begin.elapsed()
    );
    assert_eq!(
        nowhere, None,
        "room disappeared from both servers at {nowhere:?}"
    );
    assert!(!duplicated, "room existed on both servers at once");
    assert_eq!(
        (tx.rooms().0, rx.rooms().0),
        (0, 1),
        "room should finish moving to the receiver once space opens"
    );
}

/// One large room among many that together fill the budget.
#[test]
fn a_large_room_is_not_passed_over_for_long() {
    let rt = runtime();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let to = listener.local_addr().unwrap();
    let (seen, times) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut buf = vec![0; 1 << 16];
                let mut got = vec![];
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&got).to_string();
                let line = text.lines().next().unwrap().to_string();
                let len: usize = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let start = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                let mut left = len.saturating_sub(got.len() - start);
                while left > 0 {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => left -= n.min(left),
                        _ => return,
                    }
                }
                seen.send((Instant::now(), line)).unwrap();
                std::thread::sleep(Duration::from_millis(1500));
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            });
        }
    });
    let tx = start(&rt, "m-old", Siblings::Static(vec![to.to_string()]));
    // 24 x 1 MiB + 1 x 8 MiB = 32 MiB shared pool, plus 16 small rooms (16 x 64 KiB = 1 MiB
    // handoff weight) so total outgoing handoff weight exceeds 32 MiB.
    for i in 0..24u8 {
        let code = format!("SMA{i:03}");
        assert_eq!(put(tx.internal_addr, &code, &room(&code, i, 1)), 200);
    }
    for i in 0..16u8 {
        let code = format!("F0R{i:03}");
        assert_eq!(put(tx.internal_addr, &code, &room(&code, 50 + i, 0)), 200);
    }
    assert_eq!(put(tx.internal_addr, "ZZBAG1", &room("ZZBAG1", 99, 8)), 200);
    let begin = Instant::now();
    tx.drain();
    while tx.rooms().0 > 0 {
        assert!(
            begin.elapsed() < Duration::from_secs(15),
            "{} rooms left",
            tx.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let big = times
        .try_iter()
        .find(|(_, l)| l.contains("ZZBAG1"))
        .unwrap()
        .0
        - begin;
    println!(
        "LARGE sent after {big:?}, all gone after {:?}",
        begin.elapsed()
    );
    assert!(begin.elapsed() < Duration::from_secs(6));
}

/// Wrong, missing and double lengths: refused or harmless, and the budget comes back.
#[test]
fn a_wrong_length_releases_the_budget() {
    let rt = runtime();
    let rx = start(&rt, "m-new", Siblings::None);
    let to = rx.internal_addr;
    let good = room("GDDD01", 3, 1);
    let mut results = vec![];
    for round in 0..6 {
        // Too short for the body that follows.
        let mut s = head(to, "SHRT01", "Content-Length: 1000\r\n");
        let _ = s.write_all(&good);
        results.push((round, "short", status(s)));
        // No length at all, and no body.
        results.push((round, "none", status(head(to, "NNNE01", ""))));
        // Larger than allowed.
        results.push((
            round,
            "huge",
            status(head(to, "HGGE01", "Content-Length: 99999999999\r\n")),
        ));
        results.push((
            round,
            "minus",
            status(head(to, "MNNS01", "Content-Length: -1\r\n")),
        ));
        // Two different lengths.
        let two = "Content-Length: 10\r\nContent-Length: 20\r\n";
        results.push((round, "two", status(head(to, "TWWW01", two))));
        // Chunked with a small length beside it, and more than that in the chunk.
        let mut s = head(
            to,
            "BTTH01",
            "Content-Length: 10\r\nTransfer-Encoding: chunked\r\n",
        );
        let _ = write!(s, "{:x}\r\n", good.len());
        let _ = s.write_all(&good);
        let _ = s.write_all(b"\r\n0\r\n\r\n");
        results.push((round, "both", status(s)));
        // A sender that says 8 MiB and hangs up.
        let mut s = head(to, "GNNE01", "Content-Length: 8388608\r\n");
        let _ = s.write_all(&[1; 4096]);
        drop(s);
    }
    println!("LENGTHS {:?}", &results[..6]);
    assert_eq!(rx.rooms().0, 0);
    assert!(results.iter().all(|r| r.2 != 200));
    // Chunked without a length is allowed, up to the limit.
    let mut s = head(to, "GDDD01", "Transfer-Encoding: chunked\r\n");
    write!(s, "{:x}\r\n", good.len()).unwrap();
    s.write_all(&good).unwrap();
    s.write_all(b"\r\n0\r\n\r\n").unwrap();
    assert_eq!(status(s), 200);
    // The whole budget is free again: three large rooms at once, without a long wait.
    let begin = Instant::now();
    let jobs: Vec<_> = (0..3u8)
        .map(|i| {
            std::thread::spawn(move || {
                let code = format!("BGGR0{i}");
                put(to, &code, &room(&code, 10 + i, 8))
            })
        })
        .collect();
    for j in jobs {
        assert_eq!(j.join().unwrap(), 200);
    }
    assert!(
        begin.elapsed() < Duration::from_secs(4),
        "{:?}",
        begin.elapsed()
    );
}

/// If one sibling answers 429 busy and another refuses with 503, the sender keeps the room and
/// retries after a pause instead of falling back.
#[test]
fn busy_sibling_beside_refusing_sibling_retries_without_losing_room() {
    let rt = runtime();
    let rx = start(&rt, "m-new", Siblings::None);
    let refusing = TcpListener::bind("127.0.0.1:0").unwrap();
    let refusing_addr = refusing.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in refusing.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
            let _ = s.read(&mut buf);
            let _ = s.write_all(
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });

    let tx = start(
        &rt,
        "m-old",
        Siblings::Static(vec![
            rx.internal_addr.to_string(),
            refusing_addr.to_string(),
        ]),
    );
    assert_eq!(put(tx.internal_addr, "MX0001", &room("MX0001", 5, 1)), 200);

    // Fill rx's 32 MiB incoming budget with 4 incomplete 8 MiB senders.
    let mut incomplete = vec![];
    for i in 0..4 {
        let mut s = head(
            rx.internal_addr,
            &format!("HOLD{i:02}"),
            "Content-Length: 8388608\r\n",
        );
        s.write_all(&[7; 4096]).unwrap();
        incomplete.push(s);
    }
    std::thread::sleep(Duration::from_millis(150));

    tx.drain();
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(15) {
        assert_eq!(
            tx.rooms().0 + rx.rooms().0,
            1,
            "room must remain on exactly one server"
        );
        if rx.rooms().0 == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((tx.rooms().0, rx.rooms().0), (0, 1));
    drop(incomplete);
}

//! How long a player hears nothing while a server hands over its rooms to a
//! sibling that answers slowly and then refuses.
use net::{Transport, TransportEvent, WsNative};
use proto::*;
use relay::siblings::Siblings;
use relay::{Config, Relay};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

const ANSWER: Duration = Duration::from_millis(1500);
const ROOMS: usize = 24;

#[test]
fn a_room_goes_on_while_others_are_handed_over() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sibling = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                let mut buf = [0; 65536];
                let mut head = Vec::new();
                while let Ok(n) = s.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    head.extend_from_slice(&buf[..n]);
                }
                if head.starts_with(b"POST /internal/adopt") {
                    std::thread::sleep(ANSWER);
                    let _ = s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else {
                    let _ = s.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            });
        }
    });
    let r = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: std::env::temp_dir().join("handoff-pause-empty"),
            machine_id: "m-old".into(),
            siblings: Siblings::Static(vec![sibling.to_string()]),
            max_rooms: 100,
        }))
        .unwrap();
    let mut players = vec![];
    for _ in 0..ROOMS {
        let mut s = TcpStream::connect(r.addr).unwrap();
        write!(
            s,
            "POST /api/rooms HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            r.addr
        )
        .unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        assert!(text.starts_with("HTTP/1.1 201"), "{text}");
        let code = text.rsplit("\"room\":\"").next().unwrap()[..6].to_string();
        let mut ws = WsNative::connect(&format!("ws://{}/ws?room={code}", r.addr));
        while !matches!(ws.poll(), Some(TransportEvent::Open)) {
            std::thread::sleep(Duration::from_millis(2));
        }
        ws.send(&encode(&ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode(code),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        }))
        .unwrap();
        players.push((ws, Instant::now(), Duration::ZERO, false));
    }
    let begin = Instant::now();
    let mut drained = false;
    let mut last_ping = Instant::now();
    while begin.elapsed() < Duration::from_secs(16) {
        if !drained && begin.elapsed() > Duration::from_secs(1) {
            drained = true;
            r.drain();
        }
        let ping = last_ping.elapsed() > Duration::from_millis(250);
        if ping {
            last_ping = Instant::now();
        }
        for (ws, heard, gap, closed) in &mut players {
            if *closed {
                continue;
            }
            if ping {
                let _ = ws.send(&encode(&ClientMsg::Ping));
            }
            while let Some(e) = ws.poll() {
                match e {
                    TransportEvent::Message(_) => {
                        *gap = (*gap).max(heard.elapsed());
                        *heard = Instant::now();
                    }
                    TransportEvent::Closed(_) => *closed = true,
                    _ => {}
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut gaps: Vec<_> = players.iter().map(|p| p.2.as_millis()).collect();
    gaps.sort_unstable();
    let closed = players.iter().filter(|p| p.3).count();
    println!("PAUSE rooms={ROOMS} closed={closed} gaps_ms={gaps:?}");
    assert!(
        gaps[ROOMS - 1] < ANSWER.as_millis() + 1500,
        "a room stood still for {} ms",
        gaps[ROOMS - 1]
    );
}

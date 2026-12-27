//! Integration tests for bounded concurrent room handoffs and sender/receiver memory use.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use proto::{
    BlobHash, ClientMsg, ConnId, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind,
    ServerMsg,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};

const SIM_ID: u64 = 1;
const MAX_CONCURRENT_HANDOFFS: usize = 4;
const CHILD_ROLE_ENV: &str = "ARTIFICERS_HANDOFF_MEM_ROLE";
const CHILD_PEER_ENV: &str = "ARTIFICERS_HANDOFF_MEM_PEER";

fn runtime(workers: usize) -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-handoff-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn export_room_with_blobs(code: &str, seed: u8, blobs_mib: usize) -> Vec<u8> {
    let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
    r.handle(
        0,
        ConnId(1),
        ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            room: RoomCode(code.into()),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        },
        [seed.wrapping_add(1); 16],
    );
    for idx in 0..blobs_mib {
        let mut bytes = vec![seed.wrapping_mul(31).wrapping_add(idx as u8); 1 << 20];
        bytes[0] = seed;
        bytes[1] = idx as u8;
        let out = r.handle(
            0,
            ConnId(1),
            ClientMsg::Blob {
                hash: BlobHash::of(&bytes),
                offset: 0,
                bytes,
            },
            [2; 16],
        );
        assert!(
            !out.iter()
                .any(|o| matches!(o, proto::Out::Send(_, ServerMsg::Error { .. })))
        );
    }
    r.export(0)
}

fn post_adopt_raw(internal_addr: SocketAddr, code: &str, body: &[u8]) -> u16 {
    let mut s = TcpStream::connect(internal_addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let head = format!(
        "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {internal_addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp);
    String::from_utf8_lossy(&resp)
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn proc_mem_kib() -> (usize, usize) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let parse = |prefix: &str| -> usize {
        status
            .lines()
            .find(|l| l.starts_with(prefix))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    (parse("VmRSS:"), parse("VmHWM:"))
}

#[test]
fn sender_handoffs_limited_to_four_concurrent() {
    let rt = runtime(2);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sibling_addr = listener.local_addr().unwrap();

    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));

    let in_flight_srv = Arc::clone(&in_flight);
    let peak_srv = Arc::clone(&peak);
    let completed_srv = Arc::clone(&completed);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let in_flight = Arc::clone(&in_flight_srv);
            let peak = Arc::clone(&peak_srv);
            let completed = Arc::clone(&completed_srv);
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(cur, Ordering::SeqCst);

                // Read HTTP headers and declared Content-Length body.
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]);
                let content_len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut body_read = buf.len() - head_end;
                while body_read < content_len {
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => body_read += n,
                    }
                }
                std::thread::sleep(Duration::from_millis(150));
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nm-rx",
                );
                in_flight.fetch_sub(1, Ordering::SeqCst);
                completed.fetch_add(1, Ordering::SeqCst);
            });
        }
    });

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("sender-cap"),
            machine_id: "m-tx".into(),
            siblings: Siblings::Static(vec![sibling_addr.to_string()]),
            max_rooms: 100,
        }))
        .unwrap();

    let total_rooms = 10usize;
    for i in 0..total_rooms {
        let code = format!("T{i:05}");
        let body = export_room_with_blobs(&code, i as u8, 1);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
    }
    assert_eq!(relay.rooms().0, total_rooms);

    relay.drain();

    let deadline = Instant::now() + Duration::from_secs(10);
    while completed.load(Ordering::SeqCst) < total_rooms || relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for handoffs (completed={}, remaining={})",
            completed.load(Ordering::SeqCst),
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let observed_peak = peak.load(Ordering::SeqCst);
    assert!(
        observed_peak <= MAX_CONCURRENT_HANDOFFS,
        "sending handoffs exceeded limit: peak={observed_peak} (max {MAX_CONCURRENT_HANDOFFS})"
    );
    assert!(observed_peak >= 2, "expected parallel handoffs up to cap");
}

#[test]
fn receiver_adopts_limited_to_four_concurrent() {
    let rt = runtime(4);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("receiver-cap"),
            machine_id: "m-rx".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    let internal_addr = relay.internal_addr;

    let total_rooms = 10usize;
    let payloads: Vec<(String, Vec<u8>)> = (0..total_rooms)
        .map(|i| {
            let code = format!("R{i:05}");
            let body = export_room_with_blobs(&code, i as u8, 1);
            (code, body)
        })
        .collect();

    let active_reads = Arc::new(AtomicUsize::new(0));
    let peak_reads = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(std::sync::Barrier::new(total_rooms));

    let mut handles = Vec::new();
    for (code, body) in payloads {
        let active_reads = Arc::clone(&active_reads);
        let peak_reads = Arc::clone(&peak_reads);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            let mut stream = TcpStream::connect(internal_addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            barrier.wait();
            // Send Expect: 100-continue; hyper emits 100 Continue only once the handler
            // begins polling the request body (after acquiring a receiving handoff slot).
            let head = format!(
                "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {internal_addr}\r\nExpect: 100-continue\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();

            let mut resp = Vec::new();
            let mut tmp = [0u8; 256];
            let cont_end = loop {
                if let Some(pos) = resp.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0, "EOF before 100 Continue for {code}");
                resp.extend_from_slice(&tmp[..n]);
            };
            let cont = String::from_utf8_lossy(&resp[..cont_end]);
            assert!(
                cont.starts_with("HTTP/1.1 100"),
                "expected 100 Continue for {code}, got: {cont}"
            );
            resp.drain(..cont_end);

            let cur = active_reads.fetch_add(1, Ordering::SeqCst) + 1;
            peak_reads.fetch_max(cur, Ordering::SeqCst);

            // Send all but the last byte and hold open briefly; the server cannot finish
            // reading the body or release its slot until the final byte arrives.
            let split = body.len() - 1;
            stream.write_all(&body[..split]).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            active_reads.fetch_sub(1, Ordering::SeqCst);
            stream.write_all(&body[split..]).unwrap();

            let _ = stream.read_to_end(&mut resp);
            let final_head = String::from_utf8_lossy(&resp);
            assert!(
                final_head.starts_with("HTTP/1.1 200"),
                "expected 200 OK for {code}, got: {final_head}"
            );
        }));
    }

    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(relay.rooms().0, total_rooms);

    let observed_peak = peak_reads.load(Ordering::SeqCst);
    assert!(
        observed_peak <= MAX_CONCURRENT_HANDOFFS,
        "receiving handoffs exceeded limit: peak={observed_peak} (max {MAX_CONCURRENT_HANDOFFS})"
    );
    assert!(observed_peak >= 2, "expected parallel adopts up to cap");
}

#[cfg(target_os = "linux")]
#[test]
fn handoff_40_mib_measures_memory_on_both_sides() {
    match std::env::var(CHILD_ROLE_ENV).as_deref() {
        Ok("receiver") => {
            run_receiver_child();
            return;
        }
        Ok("sender") => {
            run_sender_child();
            return;
        }
        _ => {}
    }

    let exe = std::env::current_exe().unwrap();
    let mut rx_child = Command::new(&exe)
        .args([
            "--exact",
            "handoff_40_mib_measures_memory_on_both_sides",
            "--nocapture",
        ])
        .env(CHILD_ROLE_ENV, "receiver")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();

    let mut rx_stdout = BufReader::new(rx_child.stdout.take().unwrap());
    let mut ready_line = String::new();
    let rx_internal_addr = loop {
        ready_line.clear();
        let n = rx_stdout.read_line(&mut ready_line).unwrap();
        assert!(
            n > 0,
            "receiver child exited before reporting internal addr"
        );
        if let Some(addr) = ready_line.trim().strip_prefix("READY ") {
            break addr.to_string();
        }
    };

    let tx_output = Command::new(&exe)
        .args([
            "--exact",
            "handoff_40_mib_measures_memory_on_both_sides",
            "--nocapture",
        ])
        .env(CHILD_ROLE_ENV, "sender")
        .env(CHILD_PEER_ENV, &rx_internal_addr)
        .output()
        .unwrap();
    let tx_stdout = String::from_utf8_lossy(&tx_output.stdout);
    let tx_stderr = String::from_utf8_lossy(&tx_output.stderr);
    assert!(
        tx_output.status.success(),
        "sender child failed:\nstdout: {tx_stdout}\nstderr: {tx_stderr}"
    );

    let mut rx_rest = String::new();
    rx_stdout.read_to_string(&mut rx_rest).unwrap();
    let rx_status = rx_child.wait().unwrap();
    assert!(rx_status.success(), "receiver child failed:\n{rx_rest}");

    let tx_mem = tx_stdout
        .lines()
        .find(|l| l.starts_with("SENDER_MEM "))
        .expect("sender memory report");
    let rx_mem = rx_rest
        .lines()
        .find(|l| l.starts_with("RECEIVER_MEM "))
        .expect("receiver memory report");
    eprintln!("{tx_mem}");
    eprintln!("{rx_mem}");
}

#[cfg(target_os = "linux")]
fn run_receiver_child() {
    let rt = runtime(2);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("mem-rx"),
            machine_id: "m-mem-rx".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    let (rss_before, _) = proc_mem_kib();
    println!("READY {}", relay.internal_addr);
    let _ = std::io::stdout().flush();

    let deadline = Instant::now() + Duration::from_secs(20);
    while relay.rooms().0 < 10 {
        assert!(
            Instant::now() < deadline,
            "receiver timed out waiting for 10 rooms (got {})",
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let (rss_after, hwm_peak) = proc_mem_kib();
    println!(
        "RECEIVER_MEM rooms={} rss_before_kib={} peak_hwm_kib={} rss_after_kib={}",
        relay.rooms().0,
        rss_before,
        hwm_peak,
        rss_after
    );
    let _ = std::io::stdout().flush();
    // Stay under 150 MiB peak resident memory when receiving 40 MiB across 10 rooms.
    assert!(
        hwm_peak <= 150 * 1024,
        "receiver peak VmHWM too high: {hwm_peak} KiB"
    );
}

#[cfg(target_os = "linux")]
fn run_sender_child() {
    let peer = std::env::var(CHILD_PEER_ENV).unwrap();
    let rt = runtime(2);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("mem-tx"),
            machine_id: "m-mem-tx".into(),
            siblings: Siblings::Static(vec![peer]),
            max_rooms: 100,
        }))
        .unwrap();

    // Load 10 rooms x 4 MiB = 40 MiB of stored files onto the sender.
    for i in 0..10usize {
        let code = format!("M{i:05}");
        let body = export_room_with_blobs(&code, i as u8, 4);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
    }
    assert_eq!(relay.rooms().0, 10);
    let (rss_before, _) = proc_mem_kib();

    relay.drain();
    let deadline = Instant::now() + Duration::from_secs(20);
    while relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "sender timed out draining rooms (remaining={})",
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let (rss_after, hwm_peak) = proc_mem_kib();
    println!(
        "SENDER_MEM remaining={} rss_before_kib={} peak_hwm_kib={} rss_after_kib={}",
        relay.rooms().0,
        rss_before,
        hwm_peak,
        rss_after
    );
    let _ = std::io::stdout().flush();
    // Stay under 150 MiB peak resident memory when draining 40 MiB across 10 rooms.
    assert!(
        hwm_peak <= 150 * 1024,
        "sender peak VmHWM too high: {hwm_peak} KiB"
    );
}

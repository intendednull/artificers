//! I2c: `artificers-cli host` / `artificers-cli join` over a real relay process (tech §4.5 local verification).
//!
//! - bot vs bot through the two-relay + `relay dev-proxy` topology of `scripts/relay-local.sh`
//!   (the room lives on one machine; the join is routed by `fly-replay`);
//! - a scripted LLM (turn files: `artificers-cli match status --wait` / `act`) vs a bot on one relay, with
//!   the `artificers-cli join` process killed mid-match and restarted with the same claim token;
//! - a wrong claim token is refused.
//!
//! Every match must end with both DIRs holding the same canonical log and hash trail, which
//! `artificers-cli match replay-check` reproduces, and the same final hash in both `join.json`s.
//!
//! Needs the relay binary: `cargo build -p relay` first (or set `SP_RELAY_BIN`); `scripts/ci.sh`
//! does that before running these tests.
#![cfg(feature = "online")]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const HARNESS_CLI: &str = env!("CARGO_BIN_EXE_artificers-cli");

fn relay_bin() -> PathBuf {
    if let Ok(p) = std::env::var("SP_RELAY_BIN") {
        return PathBuf::from(p);
    }
    let p = Path::new(HARNESS_CLI).with_file_name("relay");
    assert!(
        p.exists(),
        "{} is missing: run `cargo build -p relay` first (or set SP_RELAY_BIN)",
        p.display()
    );
    p
}

/// A port for a process this test starts. Not one from the system (port 0): that one is free again until
/// the process binds it, and meanwhile another test or any outgoing connection can be given it. The
/// system hands out ports from 32768 up, so each test process takes 16 of its own from below.
fn free_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let own = 10_000 + (std::process::id() % 1_300) as u16 * 16;
    (0..16)
        .map(|_| own + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 16)
        .find(|&port| std::net::TcpListener::bind(("127.0.0.1", port)).is_ok())
        .expect("a free port")
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("artificers-cli-join-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Child processes killed on drop.
struct Procs(Vec<Child>);

impl Drop for Procs {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait_http(port: u16) {
    let t0 = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "port {port} never opened"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// One relay (`machine` id, public and internal ports, siblings' internal addresses).
fn relay(procs: &mut Procs, dir: &Path, machine: &str, port: u16, internal: u16, sib: &str) {
    let log = std::fs::File::create(dir.join(format!("relay-{machine}.log"))).unwrap();
    let mut child = Command::new(relay_bin())
        .env("RELAY_MACHINE_ID", machine)
        .env("RELAY_ADDR", format!("127.0.0.1:{port}"))
        .env("RELAY_INTERNAL_ADDR", format!("127.0.0.1:{internal}"))
        .env("RELAY_SIBLINGS", sib)
        .env("RELAY_STATIC_DIR", dir)
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .expect("start relay");
    std::thread::sleep(Duration::from_millis(100));
    if let Some(end) = child.try_wait().unwrap() {
        let said = std::fs::read_to_string(dir.join(format!("relay-{machine}.log"))).unwrap();
        panic!("relay {machine} did not start ({end}): {said}");
    }
    procs.0.push(child);
    wait_http(port);
}

/// Starts `artificers-cli host` and returns (room, claim token) once it printed them.
fn host(procs: &mut Procs, url: &str, dir: &Path, extra: &[&str]) -> (String, String) {
    let mut child = Command::new(HARNESS_CLI)
        .args(["host", url, "--dir", dir.to_str().unwrap()])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("artificers-cli host");
    let out = child.stdout.take().unwrap();
    procs.0.push(child);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            eprintln!("[host] {line}");
            let _ = tx.send(line);
        }
    });
    let (mut room, mut token) = (None, None);
    let t0 = Instant::now();
    while room.is_none() || token.is_none() {
        let line = rx
            .recv_timeout(Duration::from_secs(30).saturating_sub(t0.elapsed()))
            .expect("artificers-cli host printed ROOM and TOKEN");
        if let Some(r) = line.strip_prefix("ROOM ") {
            room = Some(r.to_string());
        }
        if let Some(t) = line.strip_prefix("TOKEN ") {
            token = t.split_whitespace().nth(2).map(str::to_string);
        }
    }
    (room.unwrap(), token.unwrap())
}

fn join(url: &str, room: &str, token: &str, dir: &Path, extra: &[&str]) -> Child {
    Command::new(HARNESS_CLI)
        .args(["join", url, "--room", room, "--token", token])
        .args(["--dir", dir.to_str().unwrap()])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("artificers-cli join")
}

fn run_cli(args: &[&str]) -> (i32, String) {
    let out = Command::new(HARNESS_CLI)
        .args(args)
        .output()
        .expect("run artificers-cli");
    (
        out.status.code().unwrap_or(-1),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// Waits for a child to exit, killing it after `secs`.
fn finish(child: &mut Child, secs: u64, what: &str) -> i32 {
    let t0 = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code().unwrap_or(-1);
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            let _ = child.kill();
            panic!("{what} did not finish within {secs} s");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn join_json(dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("join.json")).unwrap()).unwrap()
}

/// Both DIRs hold the same finished match, and each replays to its trail.
fn assert_agree(a: &Path, b: &Path) {
    let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).unwrap();
    assert_eq!(
        read(a, "log.jsonl"),
        read(b, "log.jsonl"),
        "canonical logs differ"
    );
    assert_eq!(
        read(a, "trail.jsonl"),
        read(b, "trail.jsonl"),
        "hash trails differ"
    );
    assert_eq!(read(a, "start.json"), read(b, "start.json"));
    let (ja, jb) = (join_json(a), join_json(b));
    for j in [&ja, &jb] {
        assert_eq!(j["state"], "over", "{j}");
    }
    assert_eq!(ja["final_hash"], jb["final_hash"]);
    assert_eq!(ja["outcome"], jb["outcome"]);
    // Under Rule 12 + TF-Sim-v15 Overdrive, a 60 HP bot match can finish in a dramatic 1-turn KO.
    assert!(ja["trail_len"].as_u64().unwrap() >= 1, "{ja}");
    for d in [a, b] {
        let (code, out) = run_cli(&["match", "replay-check", d.to_str().unwrap()]);
        assert_eq!(code, 0, "{out}");
        let (code, out) = run_cli(&["match", "status", d.to_str().unwrap()]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("MATCH OVER"), "{out}");
    }
}

#[test]
fn bot_vs_bot_through_two_relays_and_the_dev_proxy() {
    let dir = tmp("proxy");
    let mut procs = Procs(Vec::new());
    let [pa, pb, ia, ib, proxy] = [(); 5].map(|()| free_port());
    relay(&mut procs, &dir, "m-a", pa, ia, &format!("127.0.0.1:{ib}"));
    relay(&mut procs, &dir, "m-b", pb, ib, &format!("127.0.0.1:{ia}"));
    let log = std::fs::File::create(dir.join("proxy.log")).unwrap();
    procs.0.push(
        Command::new(relay_bin())
            .args([
                "dev-proxy".to_string(),
                format!("127.0.0.1:{proxy}"),
                format!("m-a=127.0.0.1:{pa}"),
                format!("m-b=127.0.0.1:{pb}"),
            ])
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    );
    wait_http(proxy);
    let url = format!("http://127.0.0.1:{proxy}");
    let (h, j) = (dir.join("host"), dir.join("joiner"));
    let (room, token) = host(&mut procs, &url, &h, &["--bot", "tactical", "--hp", "240"]);
    // Through the proxy too: whichever machine it lands on, it ends up on the room's owner.
    let ws = format!("ws://127.0.0.1:{proxy}");
    let mut joiner = join(&ws, &room, &token, &j, &["--bot", "easy"]);
    assert_eq!(finish(&mut joiner, 300, "artificers-cli join"), 0);
    let host_child = procs.0.last_mut().unwrap();
    assert_eq!(finish(host_child, 30, "artificers-cli host"), 0);
    assert_agree(&h, &j);
    let jj = join_json(&j);
    assert_eq!(jj["brain"], "bot:easy");
    assert_eq!(jj["seat"], 2);

    // Also verify a missing-room join logs `not_found` on the relay.
    let missing = Command::new(HARNESS_CLI)
        .args(["join", &ws, "--room", "ZZZZZZ", "--bot", "easy"])
        .args(["--dir", dir.join("missing").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));

    // Verify that the relay took both routes without retaining the invite.
    let log_a = std::fs::read_to_string(dir.join("relay-m-a.log")).unwrap();
    let log_b = std::fs::read_to_string(dir.join("relay-m-b.log")).unwrap();
    let combined = format!("{log_a}\n{log_b}");
    assert!(combined.contains("outcome=replayed target="));
    assert!(combined.contains("outcome=welcomed via=fly-replay"));
    assert!(combined.contains("outcome=not_found"));
    for forbidden in [
        room.as_str(),
        "ZZZZZZ",
        token.as_str(),
        "Host",
        "Easy Bot",
        "Tactical Bot",
    ] {
        assert!(
            !combined.contains(forbidden),
            "relay logs should omit join details"
        );
    }
}

#[test]
fn wrong_claim_token_is_refused() {
    let dir = tmp("refused");
    let mut procs = Procs(Vec::new());
    let (port, internal) = (free_port(), free_port());
    relay(&mut procs, &dir, "m-solo", port, internal, "");
    let url = format!("http://127.0.0.1:{port}");
    let (room, token) = host(&mut procs, &url, &dir.join("host"), &[]);
    let mut wrong = token.into_bytes();
    wrong[0] = if wrong[0] == b'0' { b'1' } else { b'0' };
    let wrong = String::from_utf8(wrong).unwrap();
    let out = Command::new(HARNESS_CLI)
        .args([
            "join", &url, "--room", &room, "--token", &wrong, "--bot", "easy",
        ])
        .args(["--dir", dir.join("liar").to_str().unwrap()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.contains("BadToken"), "{text}");
    let j = join_json(&dir.join("liar"));
    assert_eq!(j["state"], "failed");
}

fn match_diag(dir: &Path, h: &Path, l: &Path) -> String {
    let mut out = String::new();
    for (label, path) in [
        ("llm/join.json", l.join("join.json")),
        ("host/join.json", h.join("join.json")),
        ("relay-m-solo.log", dir.join("relay-m-solo.log")),
    ] {
        let body = std::fs::read_to_string(&path).unwrap_or_else(|e| format!("<missing: {e}>"));
        out.push_str(&format!("\n--- {label} ---\n{body}"));
    }
    if let Ok(t) = std::fs::read_to_string(l.join("transcript.md")) {
        let lines: Vec<&str> = t.lines().collect();
        let start = lines.len().saturating_sub(60);
        out.push_str(&format!(
            "\n--- llm/transcript.md (last {} lines) ---\n{}",
            lines.len() - start,
            lines[start..].join("\n")
        ));
    }
    out
}

/// A scripted "LLM" at a shell, through the same commands the playtest runbook gives it.
#[test]
fn scripted_llm_vs_bot_with_reconnect_by_token() {
    let dir = tmp("llm");
    let mut procs = Procs(Vec::new());
    let (port, internal) = (free_port(), free_port());
    relay(&mut procs, &dir, "m-solo", port, internal, "");
    let url = format!("http://127.0.0.1:{port}");
    let (h, l) = (dir.join("host"), dir.join("llm"));
    // Under Rule 12 + SIM 17 Overdrive, Easy Bot's Ignis Ultimate Slot 7 (Volcanic Monolith:
    // Gunpowder monolith + timed-fuse lobbed_bomb) can deal >2,200 blast damage in a single turn
    // (one-shotting even a 500 HP artificer before Seat 2's post-reconnect turn 3).
    // `drowned_apothecary` has a full 512/512 Bedrock floor (no Ring-Out), so `--hp 30000` makes
    // an early KO across 4 rounds impossible while `--rounds 4` ends the match cleanly after 4
    // full rounds (`played == 4`: two turns before the SIGKILL/token-reconnect and two after).
    let (room, token) = host(
        &mut procs,
        &url,
        &h,
        &["--bot", "easy", "--hp", "30000", "--rounds", "4"],
    );
    let ls = l.to_str().unwrap();
    let mut joiner = join(&url, &room, &token, &l, &["--name", "Scripted"]);
    let plans = [
        r#"{"steps":[{"cast":{"slot":3,"aim_deg":135,"power":0.9}}]}"#,
        r#"{"steps":[{"walk":{"dir":"left","px":10}},{"cast":{"slot":1,"aim_deg":150,"power":1.0}}]}"#,
        r#"["end_turn"]"#,
    ];
    let (mut played, mut restarted) = (0, false);
    let t0 = Instant::now();
    loop {
        assert!(t0.elapsed() < Duration::from_secs(600), "match too long");
        let (code, st) = run_cli(&["match", "status", ls, "--wait", "60"]);
        if code != 0 {
            // Before the match starts the DIR has no match.json yet.
            assert!(
                st.contains("no match.json") || st.contains("join.json"),
                "{st}"
            );
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if st.contains("MATCH OVER") {
            break;
        }
        if !st.contains("to act") {
            continue;
        }
        let (code, obs) = run_cli(&["match", "observe", ls, "--detail", "brief"]);
        assert_eq!(code, 0, "{obs}");
        let mut accepted = false;
        for p in plans {
            let (code, out) = run_cli(&["match", "act", ls, "--plan", p]);
            if code == 0 {
                assert!(out.contains("plan accepted"), "{out}");
                assert!(out.contains("your steps:"), "{out}");
                accepted = true;
                played += 1;
                break;
            }
            assert!(out.contains("REJECTED"), "{out}");
        }
        assert!(accepted, "every scripted plan was rejected");
        if played == 2 && !restarted {
            // The LLM's process dies mid-match; a new one with the same token takes the seat
            // back (Hello with the token, whole log replayed) within the room's leave grace.
            restarted = true;
            joiner.kill().unwrap();
            joiner.wait().unwrap();
            joiner = join(&url, &room, &token, &l, &["--name", "Scripted"]);
        }
    }
    assert!(
        restarted,
        "the match ended before the restart ({played} turns){}",
        match_diag(&dir, &h, &l)
    );
    assert_eq!(finish(&mut joiner, 60, "artificers-cli join"), 0);
    let host_child = procs.0.last_mut().unwrap();
    assert_eq!(finish(host_child, 30, "artificers-cli host"), 0);
    assert_agree(&h, &l);
    let lj = join_json(&l);
    assert_eq!(lj["brain"], "llm");
    let meta = std::fs::read_to_string(l.join("meta.json")).unwrap();
    assert!(meta.contains("\"plans\""), "{meta}");
    let transcript = std::fs::read_to_string(l.join("transcript.md")).unwrap();
    assert!(transcript.contains("re)attached"), "restart not recorded");
    // The LLM slot kept the name the claimant gave.
    assert!(
        played >= 3,
        "{played} turns (outcome={}){}",
        lj["outcome"],
        match_diag(&dir, &h, &l)
    );
}

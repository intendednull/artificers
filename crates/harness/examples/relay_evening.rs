//! Long-evening soak driver for a local Artificers relay child process.
//!
//! Spawns our own `relay` binary on `127.0.0.1` (never a remote server) and drives simulated pages
//! through repeated evening waves:
//! - rooms of 2 to 6 players with uploaded map blobs;
//! - short Turn-Based matches, Live Trials, and open-session Labs;
//! - rematches (multiple rooms per player group);
//! - mid-match page reloads (`SeatToken` + `resume_seq`) and silent TCP drops;
//! - parties forming, rotating invite codes via `Kick`, member reloads, silent drops, and
//!   party-mediated watchers (`OfferWatch` + `SignWatch` + `Watch`/`WatchProof`) coming and going.
//!
//! After every wave closes all client sockets, waits for natural idle expiry (`rooms=0 parties=0
//! sockets=0` on `/healthz`) and records the relay child process's memory (`/proc/<pid>/status`),
//! open sockets & FDs (`/proc/<pid>/fd`), `/healthz` counters, and join / input round-trip
//! percentiles, plus per-100-rooms linear slopes after warmup.
//!
//! Usage:
//! ```text
//! cargo build --release -p relay
//! cargo run --release -p harness --example relay_evening -- \
//!     [--seed N] [--waves W] [--cycles C] [--relay PATH]
//! ```

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use proto::{
    ActivityKind, BlobHash, ClientMsg, ErrorCode, Frames, LevelAck, LiveHash, LiveTally, LobbyOp,
    LogEntry, MatchConfig, MatchMode, MemberId, MemberToken, Outcome, PARTY_PROTO_VERSION,
    PROTO_VERSION, PartyClientMsg, PartyCode, PartyServerMsg, Presence, Role, RoomCode, SeatId,
    SeatToken, ServerMsg, TeamId, TickInput, TurnHash, WatchTicket, decode_party_server,
    decode_server, encode,
};

const SIM_ID: u64 = 1;
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const EXPIRY_TIMEOUT: Duration = Duration::from_secs(240);

// ---------------------------------------------------------------------------------------------
// Deterministic PRNG and RFC 5737 simulated household IPs

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA076_1D64_78BD_642F)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, lo: usize, hi: usize) -> usize {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() as usize % (hi - lo))
    }

    fn chance(&mut self, num: usize, den: usize) -> bool {
        self.range(0, den) < num
    }
}

/// Deterministic documentation-range client IP (RFC 5737 IPv4 + RFC 3849 IPv6 with distinct /56s)
/// so each simulated household exercises the relay's shipped per-IP limiters cleanly.
fn household_ip(id: u32) -> String {
    match id % 4 {
        0 => format!("192.0.2.{}", (id / 4) % 250 + 1),
        1 => format!("198.51.100.{}", (id / 4) % 250 + 1),
        2 => format!("203.0.113.{}", (id / 4) % 250 + 1),
        _ => {
            let group = (id / 4) + 1;
            let hi = (group >> 8) & 0xffff;
            let lo = (group & 0xff) << 8;
            format!("2001:db8:{hi:x}:{lo:x}::1")
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Minimal pure-std HTTP/1.1 + RFC 6455 binary WebSocket client

fn http_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    client_ip: Option<&str>,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("http connect: {e}"))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let ip_hdr = client_ip
        .map(|ip| format!("Fly-Client-IP: {ip}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{ip_hdr}Connection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("http write: {e}"))?;
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "http response missing header terminator".to_string())?;
    let head = String::from_utf8_lossy(&buf[..end]);
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("bad http status line: {head}"))?;
    let body = String::from_utf8_lossy(&buf[end + 4..]).into_owned();
    Ok((status, body))
}

struct WsClient {
    stream: TcpStream,
    mask_state: u32,
}

impl WsClient {
    fn connect(addr: SocketAddr, path: &str, client_ip: &str, seed: u32) -> Result<Self, String> {
        let mut stream = TcpStream::connect(addr).map_err(|e| format!("ws connect: {e}"))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let req = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {addr}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\
             Sec-WebSocket-Version: 13\r\n\
             Fly-Client-IP: {client_ip}\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("ws handshake write: {e}"))?;
        // Read response headers byte-by-byte so we never over-read into WebSocket frames.
        let mut head = Vec::with_capacity(256);
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream
                .read_exact(&mut byte)
                .map_err(|e| format!("ws handshake read: {e}"))?;
            head.push(byte[0]);
            if head.len() > 8192 {
                return Err("ws handshake headers too large".into());
            }
        }
        let head_str = String::from_utf8_lossy(&head);
        let status = head_str
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        if status != 101 {
            return Err(format!(
                "ws upgrade failed status={status}: {}",
                head_str.lines().next().unwrap_or("")
            ));
        }
        Ok(Self {
            stream,
            mask_state: seed ^ 0x5A3C_91E7,
        })
    }

    fn next_mask(&mut self) -> [u8; 4] {
        self.mask_state = self
            .mask_state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.mask_state.to_le_bytes()
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mask = self.next_mask();
        let frame = encode_ws_client_frame(opcode, payload, mask);
        self.stream
            .write_all(&frame)
            .map_err(|e| format!("ws write: {e}"))
    }

    fn send_binary(&mut self, payload: &[u8]) -> Result<(), String> {
        self.send_frame(0x2, payload)
    }

    fn recv_binary(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String> {
        let deadline = Instant::now() + timeout;
        let mut assembled = Vec::new();
        let mut in_binary = false;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err("ws recv timeout".into());
            }
            let _ = self.stream.set_read_timeout(Some(rem));
            let Some((fin, opcode, payload)) = read_ws_server_frame(&mut self.stream)? else {
                return Ok(None);
            };
            match opcode {
                0x8 => return Ok(None), // Close
                0x9 => {
                    // Ping -> Pong
                    let _ = self.send_frame(0xA, &payload);
                }
                0xA => {} // Pong
                0x2 => {
                    if fin {
                        return Ok(Some(payload));
                    }
                    assembled.clear();
                    assembled.extend_from_slice(&payload);
                    in_binary = true;
                }
                0x0 if in_binary => {
                    assembled.extend_from_slice(&payload);
                    if fin {
                        return Ok(Some(std::mem::take(&mut assembled)));
                    }
                }
                _ => {}
            }
        }
    }

    fn close_graceful(mut self) {
        let _ = self.send_frame(0x8, &[]);
        drop(self);
    }

    fn drop_silently(self) {
        drop(self.stream);
    }
}

fn encode_ws_client_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let len = payload.len();
    let mut out = Vec::with_capacity(len + 14);
    out.push(0x80 | (opcode & 0x0f));
    if len < 126 {
        out.push(0x80 | (len as u8));
    } else if len <= usize::from(u16::MAX) {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        out.push(b ^ mask[i & 3]);
    }
    out
}

fn read_ws_server_frame(stream: &mut impl Read) -> Result<Option<(bool, u8, Vec<u8>)>, String> {
    let mut hdr = [0u8; 2];
    match stream.read_exact(&mut hdr) {
        Ok(()) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::BrokenPipe
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(format!("ws header read: {e}")),
    }
    let fin = (hdr[0] & 0x80) != 0;
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    let len_code = hdr[1] & 0x7f;
    let len: usize = match len_code {
        0..=125 => usize::from(len_code),
        126 => {
            let mut b = [0u8; 2];
            stream
                .read_exact(&mut b)
                .map_err(|e| format!("ws len16: {e}"))?;
            usize::from(u16::from_be_bytes(b))
        }
        127 => {
            let mut b = [0u8; 8];
            stream
                .read_exact(&mut b)
                .map_err(|e| format!("ws len64: {e}"))?;
            usize::try_from(u64::from_be_bytes(b)).map_err(|_| "ws frame too large".to_string())?
        }
        _ => unreachable!(),
    };
    let mask = if masked {
        let mut m = [0u8; 4];
        stream
            .read_exact(&mut m)
            .map_err(|e| format!("ws mask: {e}"))?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream
            .read_exact(&mut payload)
            .map_err(|e| format!("ws payload: {e}"))?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Ok(Some((fin, opcode, payload)))
}

// ---------------------------------------------------------------------------------------------
// Protocol helpers

fn parse_json_str(body: &str, key: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("bad json {body:?}: {e}"))?;
    val.get(key)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("missing key {key:?} in {body:?}"))
}

fn create_room(addr: SocketAddr, ip: &str) -> Result<RoomCode, String> {
    let (status, body) = http_request(addr, "POST", "/api/rooms", Some(ip))?;
    if status != 201 {
        return Err(format!(
            "POST /api/rooms failed status={status} body={body}"
        ));
    }
    Ok(RoomCode(parse_json_str(&body, "room")?))
}

fn create_party(addr: SocketAddr, ip: &str) -> Result<PartyCode, String> {
    let (status, body) = http_request(addr, "POST", "/api/parties", Some(ip))?;
    if status != 201 {
        return Err(format!(
            "POST /api/parties failed status={status} body={body}"
        ));
    }
    Ok(PartyCode(parse_json_str(&body, "party")?))
}

fn recv_room<T>(
    ws: &mut WsClient,
    timeout: Duration,
    mut pred: impl FnMut(ServerMsg) -> Option<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("timed out waiting for room message".into());
        }
        let Some(raw) = ws.recv_binary(rem)? else {
            return Err("room socket closed while waiting".into());
        };
        let msg = decode_server(&raw).map_err(|e| format!("decode_server: {e:?}"))?;
        if let ServerMsg::Error { code } = &msg
            && matches!(
                code,
                ErrorCode::RoomNotFound
                    | ErrorCode::VersionMismatch
                    | ErrorCode::RoomFull
                    | ErrorCode::InProgress
            )
        {
            return Err(format!("unexpected room error: {code:?}"));
        }
        if let Some(v) = pred(msg) {
            return Ok(v);
        }
    }
}

fn recv_party<T>(
    ws: &mut WsClient,
    timeout: Duration,
    mut pred: impl FnMut(PartyServerMsg) -> Option<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("timed out waiting for party message".into());
        }
        let Some(raw) = ws.recv_binary(rem)? else {
            return Err("party socket closed while waiting".into());
        };
        let msg = decode_party_server(&raw).map_err(|e| format!("decode_party_server: {e:?}"))?;
        if let Some(v) = pred(msg) {
            return Ok(v);
        }
    }
}

struct Player {
    ws: WsClient,
    seat: SeatId,
    token: SeatToken,
    ip: String,
    name: String,
}

fn join_player(
    addr: SocketAddr,
    room: &RoomCode,
    ip: &str,
    name: &str,
    token: Option<SeatToken>,
    resume_seq: Option<u32>,
    seed: u32,
) -> Result<(Player, u64), String> {
    let t0 = Instant::now();
    let mut ws = WsClient::connect(addr, &format!("/ws?room={}", room.0), ip, seed)?;
    ws.send_binary(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: room.clone(),
        token,
        name: name.to_string(),
        role: Role::Player,
        resume_seq,
    }))?;
    let (seat, tok) = recv_room(&mut ws, IO_TIMEOUT, |m| match m {
        ServerMsg::Welcome {
            seat: Some(s),
            token: Some(t),
            ..
        } => Some((s, t)),
        _ => None,
    })?;
    let rtt_us = t0.elapsed().as_micros() as u64;
    Ok((
        Player {
            ws,
            seat,
            token: tok,
            ip: ip.to_string(),
            name: name.to_string(),
        },
        rtt_us,
    ))
}

struct PartyMemberConn {
    ws: WsClient,
    id: MemberId,
    token: MemberToken,
    ip: String,
    name: String,
}

fn join_party_member(
    addr: SocketAddr,
    code: &PartyCode,
    ip: &str,
    name: &str,
    token: Option<MemberToken>,
    seed: u32,
) -> Result<PartyMemberConn, String> {
    let mut ws = WsClient::connect(addr, &format!("/ws/party?party={}", code.0), ip, seed)?;
    ws.send_binary(&encode(&PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: code.clone(),
        token,
        secret: None,
        name: name.to_string(),
    }))?;
    let (id, tok) = recv_party(&mut ws, IO_TIMEOUT, |m| match m {
        PartyServerMsg::Welcome {
            member_id, token, ..
        } => Some((member_id, token)),
        _ => None,
    })?;
    Ok(PartyMemberConn {
        ws,
        id,
        token: tok,
        ip: ip.to_string(),
        name: name.to_string(),
    })
}

fn connect_watcher(
    addr: SocketAddr,
    room: &RoomCode,
    member: &mut PartyMemberConn,
    seed: u32,
) -> Result<WsClient, String> {
    let mut w = WsClient::connect(addr, &format!("/ws?room={}", room.0), &member.ip, seed)?;
    w.send_binary(&encode(&ClientMsg::Watch {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: room.clone(),
        resume_seq: None,
    }))?;
    let nonce = recv_room(&mut w, IO_TIMEOUT, |m| match m {
        ServerMsg::WatchChallenge { nonce } => Some(nonce),
        _ => None,
    })?;
    member.ws.send_binary(&encode(&PartyClientMsg::SignWatch {
        room: room.clone(),
        nonce,
    }))?;
    let proof = recv_party(&mut member.ws, IO_TIMEOUT, |m| match m {
        PartyServerMsg::WatchProof {
            member,
            name,
            mac,
            nonce: n,
            room: r,
        } if n == nonce && r == *room => Some(ClientMsg::WatchProof { member, name, mac }),
        _ => None,
    })?;
    w.send_binary(&encode(&proof))?;
    recv_room(&mut w, IO_TIMEOUT, |m| {
        matches!(
            m,
            ServerMsg::Welcome {
                seat: None,
                token: None,
                ..
            }
        )
        .then_some(())
    })?;
    w.send_binary(&encode(&ClientMsg::Ping))?;
    recv_room(&mut w, IO_TIMEOUT, |m| {
        matches!(m, ServerMsg::Pong).then_some(())
    })?;
    Ok(w)
}

fn upload_blob(ws: &mut WsClient, bytes: &[u8]) -> Result<BlobHash, String> {
    let hash = BlobHash::of(bytes);
    for (i, chunk) in bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
        ws.send_binary(&encode(&ClientMsg::Blob {
            hash,
            offset: (i * proto::room::BLOB_CHUNK) as u32,
            bytes: chunk.to_vec(),
        }))?;
    }
    Ok(hash)
}

// ---------------------------------------------------------------------------------------------
// Evening cycle runner

struct CycleStats {
    rooms_created: usize,
    parties_created: usize,
    watchers_joined: usize,
    reloads: usize,
    silent_drops: usize,
    join_us: Vec<u64>,
    input_us: Vec<u64>,
}

fn run_single_match(
    addr: SocketAddr,
    rng: &mut Rng,
    ip_seq: &mut u32,
    seats: usize,
    mode: MatchMode,
    mut party_watchers: Option<&mut Vec<PartyMemberConn>>,
    stats: &mut CycleStats,
) -> Result<RoomCode, String> {
    *ip_seq += 1;
    let host_ip = household_ip(*ip_seq);
    let room = create_room(addr, &host_ip)?;
    stats.rooms_created += 1;

    let mut players = Vec::with_capacity(seats);
    for idx in 0..seats {
        *ip_seq += 1;
        let ip = if idx == 0 {
            host_ip.clone()
        } else {
            household_ip(*ip_seq)
        };
        let (p, join_us) = join_player(
            addr,
            &room,
            &ip,
            &format!("P{idx}"),
            None,
            None,
            rng.next_u64() as u32,
        )?;
        stats.join_us.push(join_us);
        players.push(p);
    }

    // Upload a distinct small map blob (2..=8 KiB) to exercise blob storage and accounting.
    let blob_len = rng.range(2048, 8193);
    let mut map_bytes = vec![0u8; blob_len];
    let fill = (rng.next_u64() & 0xff) as u8;
    for (i, b) in map_bytes.iter_mut().enumerate() {
        *b = fill.wrapping_add((i % 251) as u8);
    }
    let level = upload_blob(&mut players[0].ws, &map_bytes)?;
    let mut cfg = MatchConfig::duel();
    cfg.mode = mode;
    players[0]
        .ws
        .send_binary(&encode(&ClientMsg::Lobby(LobbyOp::SetConfig(cfg))))?;
    players[0]
        .ws
        .send_binary(&encode(&ClientMsg::Lobby(LobbyOp::SetLevel(level))))?;

    for p in &mut players {
        recv_room(&mut p.ws, IO_TIMEOUT, |m| {
            matches!(m, ServerMsg::LobbyState(l) if l.level == Some(level) && l.config.mode == mode)
                .then_some(())
        })?;
        p.ws.send_binary(&encode(&ClientMsg::Lobby(LobbyOp::LevelOk {
            level,
            spawns: 6,
        })))?;
        if mode != MatchMode::Sandbox {
            p.ws.send_binary(&encode(&ClientMsg::Lobby(LobbyOp::SetReady(true))))?;
        }
    }

    if mode == MatchMode::Sandbox {
        recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
            matches!(m, ServerMsg::LobbyState(l) if l.seats.iter().any(|s| s.level_ack == LevelAck::Ok))
                .then_some(())
        })?;
        players[0]
            .ws
            .send_binary(&encode(&ClientMsg::Lobby(LobbyOp::StartOpenSession)))?;
    } else {
        recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
            matches!(m, ServerMsg::LobbyState(l)
                if l.seats.len() == seats
                    && l.seats.iter().all(|s| s.ready && s.level_ack == LevelAck::Ok))
            .then_some(())
        })?;
        players[0]
            .ws
            .send_binary(&encode(&ClientMsg::Lobby(LobbyOp::Start)))?;
    }

    // Receive Start log entry on every seat and capture the match seed.
    let mut match_seed = 0u64;
    for p in &mut players {
        let seed = recv_room(&mut p.ws, IO_TIMEOUT, |m| match m {
            ServerMsg::Log {
                entry: LogEntry::Start(st),
                ..
            } => Some(st.seed),
            ServerMsg::Log {
                entry: LogEntry::OpenStart { start, .. },
                ..
            } => Some(start.seed),
            _ => None,
        })?;
        match_seed = seed;
    }

    // Optional party-mediated watchers coming and going during the match.
    let mut active_watchers: Vec<WsClient> = Vec::new();
    if mode != MatchMode::Sandbox
        && let Some(members) = party_watchers.as_deref_mut()
        && members.len() >= 2
    {
        players[0]
            .ws
            .send_binary(&encode(&ClientMsg::WantWatchTicket))?;
        let ticket: WatchTicket = recv_room(&mut players[0].ws, IO_TIMEOUT, |m| match m {
            ServerMsg::WatchTicket(t) => Some(t),
            _ => None,
        })?;
        members[0]
            .ws
            .send_binary(&encode(&PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Game,
                room: room.clone(),
                replacing: None,
            }))?;
        members[0]
            .ws
            .send_binary(&encode(&PartyClientMsg::OfferWatch {
                room: room.clone(),
                ticket,
            }))?;
        recv_party(&mut members[1].ws, IO_TIMEOUT, |m| {
            matches!(m, PartyServerMsg::State(s) if s.watchable).then_some(())
        })?;
        // First watcher joins, checks pong, then leaves; second watcher joins and stays briefly.
        let w1 = connect_watcher(addr, &room, &mut members[1], rng.next_u64() as u32)?;
        stats.watchers_joined += 1;
        w1.close_graceful();
        let watcher_idx = if members.len() > 2 { 2 } else { 1 };
        let w2 = connect_watcher(
            addr,
            &room,
            &mut members[watcher_idx],
            rng.next_u64() as u32,
        )?;
        stats.watchers_joined += 1;
        active_watchers.push(w2);
    }

    match mode {
        MatchMode::Duel | MatchMode::Squad | MatchMode::FreeForAll => {
            let active = (match_seed % seats as u64) as usize;
            let active_seat = players[active].seat;
            let aim = (rng.range(10, 4000)) as u16;
            let t0 = Instant::now();
            players[active].ws.send_binary(&encode(&ClientMsg::Input {
                seat: active_seat,
                turn: 0,
                frames: Frames::encode(&[TickInput {
                    buttons: 0,
                    aim,
                    act: None,
                }]),
            }))?;
            for p in &mut players {
                recv_room(&mut p.ws, IO_TIMEOUT, |m| {
                    matches!(
                        m,
                        ServerMsg::Log {
                            entry: LogEntry::Input { turn: 0, .. },
                            ..
                        }
                    )
                    .then_some(())
                })?;
            }
            stats.input_us.push(t0.elapsed().as_micros() as u64);

            // Mid-match reload for a non-host seat.
            if seats >= 2 && rng.chance(2, 3) {
                let target = seats - 1;
                let tok = players[target].token.clone();
                let ip = players[target].ip.clone();
                let name = players[target].name.clone();
                let old = players.remove(target);
                old.ws.drop_silently();
                let (reloaded, join_us) = join_player(
                    addr,
                    &room,
                    &ip,
                    &name,
                    Some(tok),
                    Some(0),
                    rng.next_u64() as u32,
                )?;
                stats.join_us.push(join_us);
                stats.reloads += 1;
                players.push(reloaded);
            }

            // Finish turn 0 -> turn 1, then turn 1 -> Over.
            let next_active = (active + 1) % seats;
            let next_seat = players[next_active].seat;
            for p in &mut players {
                p.ws.send_binary(&encode(&ClientMsg::TurnHash(TurnHash {
                    turn: 0,
                    tick: 12,
                    hash: 0x1111_2222_3333_4444 ^ match_seed,
                    next_seat: Some(next_seat),
                })))?;
            }
            let aim2 = aim.wrapping_add(13);
            let t1 = Instant::now();
            players[next_active]
                .ws
                .send_binary(&encode(&ClientMsg::Input {
                    seat: next_seat,
                    turn: 1,
                    frames: Frames::encode(&[TickInput {
                        buttons: 0,
                        aim: aim2,
                        act: None,
                    }]),
                }))?;
            for p in &mut players {
                recv_room(&mut p.ws, IO_TIMEOUT, |m| {
                    matches!(
                        m,
                        ServerMsg::Log {
                            entry: LogEntry::Input { turn: 1, .. },
                            ..
                        }
                    )
                    .then_some(())
                })?;
            }
            stats.input_us.push(t1.elapsed().as_micros() as u64);

            // One player leaves without a word before final hash if >= 3 players (majority stays).
            if seats >= 3 && rng.chance(1, 2) {
                let quitter = players.pop().expect("at least 3 players");
                quitter.ws.drop_silently();
                stats.silent_drops += 1;
            }
            for p in &mut players {
                p.ws.send_binary(&encode(&ClientMsg::TurnHash(TurnHash {
                    turn: 1,
                    tick: 24,
                    hash: 0x5555_6666_7777_8888 ^ match_seed,
                    next_seat: None,
                })))?;
            }
            players[0].ws.send_binary(&encode(&ClientMsg::Ping))?;
            recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
                matches!(m, ServerMsg::Pong).then_some(())
            })?;
        }
        MatchMode::Live => {
            let mut last_tick = 0u32;
            for step in 0..3u16 {
                let aim = 100 + step * 7;
                let t0 = Instant::now();
                for p in &mut players {
                    p.ws.send_binary(&encode(&ClientMsg::LiveInput {
                        seat: p.seat,
                        frames: Frames::encode(&[TickInput {
                            buttons: 0,
                            aim,
                            act: None,
                        }]),
                    }))?;
                }
                for p in &mut players {
                    let ft = recv_room(&mut p.ws, IO_TIMEOUT, |m| match m {
                        ServerMsg::Log {
                            entry:
                                LogEntry::Bundle {
                                    first_tick, inputs, ..
                                },
                            ..
                        } if inputs
                            .first()
                            .is_some_and(|f| f.decode().any(|t| t.aim == aim)) =>
                        {
                            Some(first_tick + proto::BUNDLE_TICKS)
                        }
                        _ => None,
                    })?;
                    last_tick = last_tick.max(ft);
                }
                stats.input_us.push(t0.elapsed().as_micros() as u64);

                // Mid-match reload on step 1.
                if step == 1 && seats >= 2 && rng.chance(2, 3) {
                    let target = seats - 1;
                    let tok = players[target].token.clone();
                    let ip = players[target].ip.clone();
                    let name = players[target].name.clone();
                    let old = players.remove(target);
                    old.ws.drop_silently();
                    let (reloaded, join_us) = join_player(
                        addr,
                        &room,
                        &ip,
                        &name,
                        Some(tok),
                        Some(0),
                        rng.next_u64() as u32,
                    )?;
                    stats.join_us.push(join_us);
                    stats.reloads += 1;
                    players.push(reloaded);
                }
            }
            // Silent drop before outcome if >= 3 players.
            if seats >= 3 && rng.chance(1, 2) {
                let quitter = players.pop().expect("at least 3 players");
                quitter.ws.drop_silently();
                stats.silent_drops += 1;
            }
            // Conclude the Live Trial cleanly so TrialReport counts and delayed tail freezes.
            let win_team = TeamId(0);
            for p in &mut players {
                p.ws.send_binary(&encode(&ClientMsg::LiveHash(LiveHash {
                    tick: last_tick.max(proto::BUNDLE_TICKS),
                    hash: 0x9999_AAAA_BBBB_CCCC ^ match_seed,
                    ended: true,
                    outcome: Some(Outcome::Win(win_team)),
                    tally: Some(LiveTally {
                        knockouts: 2,
                        taken: 1,
                    }),
                })))?;
            }
            players[0].ws.send_binary(&encode(&ClientMsg::Ping))?;
            recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
                matches!(m, ServerMsg::Pong).then_some(())
            })?;
        }
        MatchMode::Sandbox => {
            let aim = 321u16;
            let host_seat = players[0].seat;
            let t0 = Instant::now();
            players[0].ws.send_binary(&encode(&ClientMsg::LiveInput {
                seat: host_seat,
                frames: Frames::encode(&[TickInput {
                    buttons: 0,
                    aim,
                    act: None,
                }]),
            }))?;
            recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
                matches!(m, ServerMsg::Log { entry: LogEntry::Bundle { inputs, .. }, .. }
                    if inputs.first().is_some_and(|f| f.decode().any(|t| t.aim == aim)))
                .then_some(())
            })?;
            stats.input_us.push(t0.elapsed().as_micros() as u64);
            // Voluntary seat leave before closing.
            if seats >= 2 {
                let seat = players[1].seat;
                players[1]
                    .ws
                    .send_binary(&encode(&ClientMsg::LeaveSeat(seat)))?;
            }
            players[0].ws.send_binary(&encode(&ClientMsg::Ping))?;
            recv_room(&mut players[0].ws, IO_TIMEOUT, |m| {
                matches!(m, ServerMsg::Pong).then_some(())
            })?;
        }
    }

    for w in active_watchers {
        w.close_graceful();
    }
    // Mix graceful closes and silent drops at match end.
    for (idx, p) in players.into_iter().enumerate() {
        if idx % 2 == 1 {
            p.ws.drop_silently();
            stats.silent_drops += 1;
        } else {
            p.ws.close_graceful();
        }
    }
    Ok(room)
}

fn run_evening_cycle(
    addr: SocketAddr,
    rng: &mut Rng,
    ip_seq: &mut u32,
    stats: &mut CycleStats,
) -> Result<(), String> {
    // 1. Form a party of 2..=4 members with presence updates, a reload, and an optional kick/rotation.
    *ip_seq += 1;
    let leader_ip = household_ip(*ip_seq);
    let party_code = create_party(addr, &leader_ip)?;
    stats.parties_created += 1;
    let party_size = rng.range(2, 5);
    let mut members = Vec::with_capacity(party_size);
    for i in 0..party_size {
        *ip_seq += 1;
        let ip = if i == 0 {
            leader_ip.clone()
        } else {
            household_ip(*ip_seq)
        };
        members.push(join_party_member(
            addr,
            &party_code,
            &ip,
            &format!("Friend{i}"),
            None,
            rng.next_u64() as u32,
        )?);
    }
    members[0]
        .ws
        .send_binary(&encode(&PartyClientMsg::SetPresence(Presence::InLab)))?;
    // Member reload on the party socket.
    if members.len() >= 2 && rng.chance(1, 2) {
        let old = members.remove(1);
        let tok = old.token.clone();
        let ip = old.ip.clone();
        let name = old.name.clone();
        old.ws.drop_silently();
        let back = join_party_member(
            addr,
            &party_code,
            &ip,
            &name,
            Some(tok),
            rng.next_u64() as u32,
        )?;
        stats.reloads += 1;
        members.insert(1, back);
    }

    // 2. Initial match + 1..=2 rematches for this group (2..=6 players, Turns / Live / Sandbox).
    let seats = rng.range(2, 7);
    let rematches = rng.range(1, 3);
    for r in 0..=rematches {
        let mode = match rng.range(0, 5) {
            0 | 1 => MatchMode::FreeForAll,
            2 | 3 => MatchMode::Live,
            _ => MatchMode::Sandbox,
        };
        let watchers_opt = if r == 0 { Some(&mut members) } else { None };
        let _room = run_single_match(addr, rng, ip_seq, seats, mode, watchers_opt, stats)?;
    }

    // 3. Exercise party code rotation (retired alias) on ~1/3 of parties via Kick.
    if members.len() >= 3 && rng.chance(1, 3) {
        let victim_id = members.last().expect("3+ members").id;
        members[0]
            .ws
            .send_binary(&encode(&PartyClientMsg::Kick(victim_id)))?;
        let mut kicked = members.pop().expect("victim");
        let _ = recv_party(&mut kicked.ws, Duration::from_secs(2), |m| {
            matches!(m, PartyServerMsg::Kicked).then_some(())
        });
    }

    // 4. Close party members: mix voluntary Leave and silent TCP drops.
    for (idx, mut m) in members.into_iter().enumerate() {
        if idx == 0 {
            let _ = m.ws.send_binary(&encode(&PartyClientMsg::Leave));
            m.ws.close_graceful();
        } else {
            m.ws.drop_silently();
            stats.silent_drops += 1;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Process, FD, and /healthz telemetry + slope calculation

#[derive(Clone, Debug, Default)]
struct ProcSample {
    vm_rss_kib: u64,
    vm_data_kib: u64,
    vm_hwm_kib: u64,
    threads: u64,
    open_fds: usize,
    open_sockets: usize,
}

fn sample_proc(pid: u32) -> ProcSample {
    let mut out = ProcSample::default();
    if let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
        for line in status.lines() {
            let mut parts = line.split_whitespace();
            let Some(k) = parts.next() else { continue };
            let Some(v) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
                continue;
            };
            match k {
                "VmRSS:" => out.vm_rss_kib = v,
                "VmData:" => out.vm_data_kib = v,
                "VmHWM:" => out.vm_hwm_kib = v,
                "Threads:" => out.threads = v,
                _ => {}
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) {
        for entry in entries.flatten() {
            out.open_fds += 1;
            if let Ok(target) = std::fs::read_link(entry.path())
                && target.to_string_lossy().starts_with("socket:[")
            {
                out.open_sockets += 1;
            }
        }
    }
    out
}

fn healthz(addr: SocketAddr) -> Result<BTreeMap<String, String>, String> {
    let (status, body) = http_request(addr, "GET", "/healthz", None)?;
    if status != 200 {
        return Err(format!("/healthz status={status} body={body}"));
    }
    let mut map = BTreeMap::new();
    for tok in body.split_whitespace() {
        if let Some((k, v)) = tok.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        }
    }
    Ok(map)
}

fn healthz_u64(m: &BTreeMap<String, String>, key: &str) -> u64 {
    m.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn pct(samples: &[u64], p: f64) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut v = samples.to_vec();
    v.sort_unstable();
    let idx = ((v.len() - 1) as f64 * p).round() as usize;
    v[idx]
}

/// Ordinary least-squares slope per 100 rooms over `(rooms, value)` checkpoints.
fn slope_per_100(points: &[(f64, f64)]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    let n = points.len() as f64;
    let mean_x = points.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let mean_y = points.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for &(x, y) in points {
        let dx = x - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    if den == 0.0 { 0.0 } else { (num / den) * 100.0 }
}

// ---------------------------------------------------------------------------------------------
// Child relay process management (127.0.0.1 only)

struct RelayProc {
    child: Child,
    addr: SocketAddr,
    dir: PathBuf,
}

impl Drop for RelayProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_loopback_port() -> Result<u16, String> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind port: {e}"))?;
    Ok(l.local_addr()
        .map_err(|e| format!("local_addr: {e}"))?
        .port())
}

fn find_relay_bin(explicit: Option<&str>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        return Ok(PathBuf::from(p));
    }
    if let Ok(p) = std::env::var("SP_RELAY_BIN")
        && !p.is_empty()
    {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let candidates = [
        exe.with_file_name("relay"),
        exe.parent()
            .and_then(Path::parent)
            .map(|p| p.join("relay"))
            .unwrap_or_default(),
        PathBuf::from("target/release/relay"),
        PathBuf::from("target/debug/relay"),
    ];
    for c in candidates {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err("relay binary not found; build with `cargo build --release -p relay` or pass --relay PATH / SP_RELAY_BIN".into())
}

fn start_child_relay(bin: &Path, seed: u64) -> Result<RelayProc, String> {
    let port = free_loopback_port()?;
    let internal_port = free_loopback_port()?;
    let dir = std::env::temp_dir().join(format!(
        "artificers-relay-evening-{}-{seed}-{port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir: {e}"))?;
    let log = std::fs::File::create(dir.join("relay.log")).map_err(|e| format!("log: {e}"))?;
    // `FLY_APP_NAME` + empty `RELAY_SIBLINGS=","` enables the relay's shipped Fly-Client-IP
    // extraction on localhost with zero sibling DNS traffic and zero changes to shipped limits.
    let mut child = Command::new(bin)
        .env("RELAY_ADDR", format!("127.0.0.1:{port}"))
        .env("RELAY_INTERNAL_ADDR", format!("127.0.0.1:{internal_port}"))
        .env("RELAY_STATIC_DIR", &dir)
        .env("RELAY_MACHINE_ID", format!("evening-{seed}"))
        .env("RELAY_SIBLINGS", ",")
        .env("FLY_APP_NAME", "local-evening-test")
        .stdout(Stdio::from(
            log.try_clone().map_err(|e| format!("log clone: {e}"))?,
        ))
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Some(st) = child.try_wait().map_err(|e| format!("try_wait: {e}"))? {
            let text = std::fs::read_to_string(dir.join("relay.log")).unwrap_or_default();
            return Err(format!("relay exited early ({st}): {text}"));
        }
        if healthz(addr).is_ok() {
            return Ok(RelayProc { child, addr, dir });
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("timed out waiting for localhost relay /healthz".into())
}

// ---------------------------------------------------------------------------------------------
// CLI entry point

fn parse_args() -> Result<(u64, usize, usize, Option<String>), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut seed = 1u64;
    let mut waves = 4usize;
    let mut cycles = 20usize;
    let mut relay = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                seed = args
                    .get(i)
                    .ok_or("missing --seed value")?
                    .parse()
                    .map_err(|_| "bad --seed")?;
            }
            "--waves" => {
                i += 1;
                waves = args
                    .get(i)
                    .ok_or("missing --waves value")?
                    .parse()
                    .map_err(|_| "bad --waves")?;
            }
            "--cycles" => {
                i += 1;
                cycles = args
                    .get(i)
                    .ok_or("missing --cycles value")?
                    .parse()
                    .map_err(|_| "bad --cycles")?;
            }
            "--relay" => {
                i += 1;
                relay = Some(args.get(i).ok_or("missing --relay value")?.clone());
            }
            other => {
                if let Ok(n) = other.parse::<u64>() {
                    seed = n;
                } else {
                    return Err(format!("unknown argument: {other}"));
                }
            }
        }
        i += 1;
    }
    Ok((seed, waves, cycles, relay))
}

fn main() {
    if let Err(e) = run() {
        eprintln!("relay_evening: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let (seed, waves, cycles_per_wave, relay_arg) = parse_args()?;
    let bin = find_relay_bin(relay_arg.as_deref())?;
    let proc = start_child_relay(&bin, seed)?;
    let pid = proc.child.id();
    let mut rng = Rng::new(seed);
    let mut ip_seq = (seed as u32).wrapping_mul(10_000);

    let init_proc = sample_proc(pid);
    let init_hz = healthz(proc.addr)?;
    println!(
        "relay_evening seed={seed} waves={waves} cycles_per_wave={cycles_per_wave} pid={pid} addr={}",
        proc.addr
    );
    println!(
        "wave=0 rooms_cum=0 parties_cum=0 rss_kib={} data_kib={} hwm_kib={} threads={} fds={} sockets={} hz_rooms={} hz_parties={} hz_sockets={} join_p50_us=0 join_p99_us=0 input_p50_us=0 input_p99_us=0",
        init_proc.vm_rss_kib,
        init_proc.vm_data_kib,
        init_proc.vm_hwm_kib,
        init_proc.threads,
        init_proc.open_fds,
        init_proc.open_sockets,
        healthz_u64(&init_hz, "rooms"),
        healthz_u64(&init_hz, "parties"),
        healthz_u64(&init_hz, "sockets"),
    );

    let mut total_rooms = 0usize;
    let mut total_parties = 0usize;
    let mut rss_pts = Vec::new();
    let mut data_pts = Vec::new();
    let mut sock_pts = Vec::new();
    let mut fd_pts = Vec::new();

    for wave in 1..=waves {
        let mut stats = CycleStats {
            rooms_created: 0,
            parties_created: 0,
            watchers_joined: 0,
            reloads: 0,
            silent_drops: 0,
            join_us: Vec::new(),
            input_us: Vec::new(),
        };
        for _ in 0..cycles_per_wave {
            run_evening_cycle(proc.addr, &mut rng, &mut ip_seq, &mut stats)?;
        }
        total_rooms += stats.rooms_created;
        total_parties += stats.parties_created;

        // Wait for all rooms, parties, and sockets to expire naturally under shipped relay TTLs.
        let expire_start = Instant::now();
        let hz = loop {
            let h = healthz(proc.addr)?;
            if healthz_u64(&h, "rooms") == 0
                && healthz_u64(&h, "parties") == 0
                && healthz_u64(&h, "sockets") == 0
            {
                break h;
            }
            if expire_start.elapsed() > EXPIRY_TIMEOUT {
                return Err(format!("timed out waiting for wave {wave} expiry: {h:?}"));
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        std::thread::sleep(Duration::from_millis(250));
        let p = sample_proc(pid);
        println!(
            "wave={wave} rooms_cum={total_rooms} parties_cum={total_parties} watchers={} reloads={} drops={} rss_kib={} data_kib={} hwm_kib={} threads={} fds={} sockets={} hz_rooms={} hz_parties={} hz_sockets={} join_p50_us={} join_p99_us={} input_p50_us={} input_p99_us={}",
            stats.watchers_joined,
            stats.reloads,
            stats.silent_drops,
            p.vm_rss_kib,
            p.vm_data_kib,
            p.vm_hwm_kib,
            p.threads,
            p.open_fds,
            p.open_sockets,
            healthz_u64(&hz, "rooms"),
            healthz_u64(&hz, "parties"),
            healthz_u64(&hz, "sockets"),
            pct(&stats.join_us, 0.50),
            pct(&stats.join_us, 0.99),
            pct(&stats.input_us, 0.50),
            pct(&stats.input_us, 0.99),
        );
        // Record post-warmup points (wave >= 2) for slope calculation.
        if wave >= 2 || waves <= 2 {
            rss_pts.push((total_rooms as f64, p.vm_rss_kib as f64));
            data_pts.push((total_rooms as f64, p.vm_data_kib as f64));
            sock_pts.push((total_rooms as f64, p.open_sockets as f64));
            fd_pts.push((total_rooms as f64, p.open_fds as f64));
        }
    }

    println!(
        "summary seed={seed} total_rooms={total_rooms} total_parties={total_parties} rss_kib_per_100_rooms={:.1} data_kib_per_100_rooms={:.1} sockets_per_100_rooms={:.2} fds_per_100_rooms={:.2}",
        slope_per_100(&rss_pts),
        slope_per_100(&data_pts),
        slope_per_100(&sock_pts),
        slope_per_100(&fd_pts),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_frame_round_trip_handles_small_and_medium_payloads() {
        for len in [0usize, 5, 125, 126, 4096] {
            let payload: Vec<u8> = (0..len).map(|i| (i * 37 % 251) as u8).collect();
            let raw = encode_ws_client_frame(0x2, &payload, [0x12, 0x34, 0x56, 0x78]);
            let mut cursor = std::io::Cursor::new(raw);
            let (fin, op, got) = read_ws_server_frame(&mut cursor).unwrap().unwrap();
            assert!(fin);
            assert_eq!(op, 0x2);
            assert_eq!(got, payload);
        }
    }

    #[test]
    fn linear_slope_per_100_rooms_is_exact() {
        let flat = [(100.0, 20_000.0), (200.0, 20_000.0), (300.0, 20_000.0)];
        assert!((slope_per_100(&flat)).abs() < 1e-9);
        let growing = [(100.0, 20_000.0), (200.0, 20_500.0), (300.0, 21_000.0)];
        assert!((slope_per_100(&growing) - 500.0).abs() < 1e-9);
    }
}

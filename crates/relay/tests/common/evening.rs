//! Shared long-evening soak driver used by both `crates/relay/tests/relay_evening.rs` and
//! `crates/harness/examples/relay_evening.rs`.
//!
//! Uses `net::WsNative` over loopback (`127.0.0.1`) with RFC 5737 / RFC 3849 `Fly-Client-IP`
//! headers so every room, party, reload, watcher, rematch, and silent TCP drop exercises the real
//! WebSocket path without hitting any remote host or altering shipped relay limits.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use net::{Transport, TransportEvent, WsNative};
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
// Deterministic PRNG and RFC 5737 / RFC 3849 household IPs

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
            lo
        } else {
            lo + (self.next_u64() as usize % (hi - lo))
        }
    }

    fn chance(&mut self, num: usize, den: usize) -> bool {
        self.range(0, den) < num
    }
}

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
// Minimal HTTP/1.1 + WsNative protocol helpers

fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    client_ip: Option<&str>,
) -> Result<(u16, String), String> {
    let mut s = TcpStream::connect(addr).map_err(|e| format!("http connect: {e}"))?;
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(IO_TIMEOUT));
    let _ = s.set_write_timeout(Some(IO_TIMEOUT));
    let ip_hdr = client_ip
        .map(|ip| format!("Fly-Client-IP: {ip}\r\n"))
        .unwrap_or_default();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n{ip_hdr}Connection: close\r\n\r\n"
    )
    .map_err(|e| format!("http write: {e}"))?;
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "http response missing header terminator".to_string())?;
    let head = String::from_utf8_lossy(&buf[..end]);
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .ok_or_else(|| format!("bad http status: {head}"))?;
    Ok((
        status,
        String::from_utf8_lossy(&buf[end + 4..]).into_owned(),
    ))
}

fn post_json_str(addr: SocketAddr, path: &str, ip: &str, key: &str) -> Result<String, String> {
    let (status, body) = http_req(addr, "POST", path, Some(ip))?;
    if status != 201 {
        return Err(format!("POST {path} failed status={status} body={body}"));
    }
    let val: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("bad json {body:?}: {e}"))?;
    val.get(key)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("missing {key:?} in {body:?}"))
}

struct TimedWs {
    ws: WsNative,
    page: String,
    opened_at: Instant,
}

impl TimedWs {
    fn lived_ms(&self) -> u128 {
        self.opened_at.elapsed().as_millis()
    }

    fn close(mut self) {
        self.ws.close();
    }

    fn abort(self) {
        self.ws.abort();
    }
}

fn ws_open(addr: SocketAddr, path: &str, ip: &str, page: &str) -> Result<TimedWs, String> {
    let opened_at = Instant::now();
    let mut ws =
        WsNative::connect_with_headers(&format!("ws://{addr}{path}"), &[("Fly-Client-IP", ip)]);
    let deadline = opened_at + IO_TIMEOUT;
    while Instant::now() < deadline {
        match ws.poll() {
            Some(TransportEvent::Open) => {
                return Ok(TimedWs {
                    ws,
                    page: page.to_string(),
                    opened_at,
                });
            }
            Some(TransportEvent::Closed(r)) => {
                return Err(format!(
                    "step=ws_open({path}) page={page} lived_ms={}: ws closed while opening: {r:?}",
                    opened_at.elapsed().as_millis()
                ));
            }
            _ => std::thread::sleep(Duration::from_micros(200)),
        }
    }
    Err(format!(
        "step=ws_open({path}) page={page} lived_ms={}: timed out opening ws",
        opened_at.elapsed().as_millis()
    ))
}

fn send_bin(ws: &mut TimedWs, step: &str, bytes: &[u8]) -> Result<(), String> {
    ws.ws.send(bytes).map_err(|_| {
        format!(
            "step={step} page={} lived_ms={}: ws send failed",
            ws.page,
            ws.lived_ms()
        )
    })
}

fn recv_ws<T>(
    ws: &mut TimedWs,
    step: &str,
    timeout: Duration,
    mut parse: impl FnMut(&[u8]) -> Result<Option<T>, String>,
) -> Result<T, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match ws.ws.poll() {
            Some(TransportEvent::Message(raw)) => {
                if let Some(v) = parse(&raw).map_err(|e| {
                    format!(
                        "step={step} page={} lived_ms={}: {e}",
                        ws.page,
                        ws.lived_ms()
                    )
                })? {
                    return Ok(v);
                }
            }
            Some(TransportEvent::Closed(r)) => {
                return Err(format!(
                    "step={step} page={} lived_ms={}: ws closed while waiting: {r:?}",
                    ws.page,
                    ws.lived_ms()
                ));
            }
            _ => std::thread::sleep(Duration::from_micros(200)),
        }
    }
    Err(format!(
        "step={step} page={} lived_ms={}: timed out waiting for ws message",
        ws.page,
        ws.lived_ms()
    ))
}

fn recv_room<T>(
    ws: &mut TimedWs,
    step: &str,
    mut pred: impl FnMut(ServerMsg) -> Option<T>,
) -> Result<T, String> {
    recv_ws(ws, step, IO_TIMEOUT, |raw| {
        let msg = decode_server(raw).map_err(|e| format!("decode_server: {e:?}"))?;
        if let ServerMsg::Error { code } = &msg
            && matches!(
                code,
                ErrorCode::RoomNotFound
                    | ErrorCode::VersionMismatch
                    | ErrorCode::RoomFull
                    | ErrorCode::InProgress
            )
        {
            return Err(format!("room error {code:?}"));
        }
        Ok(pred(msg))
    })
}

fn recv_party<T>(
    ws: &mut TimedWs,
    step: &str,
    timeout: Duration,
    mut pred: impl FnMut(PartyServerMsg) -> Option<T>,
) -> Result<T, String> {
    recv_ws(ws, step, timeout, |raw| {
        let msg = decode_party_server(raw).map_err(|e| format!("decode_party_server: {e:?}"))?;
        if let PartyServerMsg::Error { code } = &msg {
            return Err(format!("party error {code:?}"));
        }
        Ok(pred(msg))
    })
}

// ---------------------------------------------------------------------------------------------
// Evening workload driver

#[derive(Default)]
pub struct WaveStats {
    pub rooms_created: usize,
    pub parties_created: usize,
    pub watchers_joined: usize,
    pub reloads: usize,
    pub silent_drops: usize,
    pub peak_history_bytes: usize,
    pub join_us: Vec<u64>,
    pub input_us: Vec<u64>,
}

struct Player {
    ws: TimedWs,
    seat: SeatId,
    token: SeatToken,
    ip: String,
    name: String,
}

struct PartyMember {
    ws: TimedWs,
    id: MemberId,
    token: MemberToken,
    ip: String,
    name: String,
}

pub struct EveningDriver {
    addr: SocketAddr,
    rng: Rng,
    ip_seq: u32,
}

impl EveningDriver {
    pub fn new(addr: SocketAddr, seed: u64) -> Self {
        Self {
            addr,
            rng: Rng::new(seed),
            ip_seq: (seed as u32).wrapping_mul(10_000),
        }
    }

    fn next_ip(&mut self) -> String {
        self.ip_seq = self.ip_seq.wrapping_add(1);
        household_ip(self.ip_seq)
    }

    fn join_player(
        &self,
        room: &RoomCode,
        ip: &str,
        name: &str,
        token: Option<SeatToken>,
        resume_seq: Option<u32>,
    ) -> Result<(Player, u64), String> {
        let t0 = Instant::now();
        let kind = if token.is_some() { "reload" } else { "join" };
        let page = format!("{name}@{}/{kind}", room.0);
        let mut ws = ws_open(self.addr, &format!("/ws?room={}", room.0), ip, &page)?;
        send_bin(
            &mut ws,
            &format!("player_{kind}_hello"),
            &encode(&ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: SIM_ID,
                room: room.clone(),
                token,
                name: name.to_string(),
                role: Role::Player,
                resume_seq,
            }),
        )?;
        let (seat, tok) = recv_room(&mut ws, &format!("player_{kind}_welcome"), |m| match m {
            ServerMsg::Welcome {
                seat: Some(s),
                token: Some(t),
                ..
            } => Some((s, t)),
            _ => None,
        })?;
        Ok((
            Player {
                ws,
                seat,
                token: tok,
                ip: ip.to_string(),
                name: name.to_string(),
            },
            t0.elapsed().as_micros() as u64,
        ))
    }

    fn join_party_member(
        &self,
        code: &PartyCode,
        ip: &str,
        name: &str,
        token: Option<MemberToken>,
    ) -> Result<PartyMember, String> {
        let kind = if token.is_some() { "reload" } else { "join" };
        let page = format!("{name}@party:{}/{kind}", code.0);
        let mut ws = ws_open(self.addr, &format!("/ws/party?party={}", code.0), ip, &page)?;
        send_bin(
            &mut ws,
            &format!("party_{kind}_hello"),
            &encode(&PartyClientMsg::Hello {
                proto: PARTY_PROTO_VERSION,
                code: code.clone(),
                token,
                secret: None,
                name: name.to_string(),
            }),
        )?;
        let (id, tok) =
            recv_party(
                &mut ws,
                &format!("party_{kind}_welcome"),
                IO_TIMEOUT,
                |m| match m {
                    PartyServerMsg::Welcome {
                        member_id, token, ..
                    } => Some((member_id, token)),
                    _ => None,
                },
            )?;
        Ok(PartyMember {
            ws,
            id,
            token: tok,
            ip: ip.to_string(),
            name: name.to_string(),
        })
    }

    fn open_watcher(&self, room: &RoomCode, member: &mut PartyMember) -> Result<TimedWs, String> {
        let page = format!("watcher({})@{}", member.name, room.0);
        let mut ws = ws_open(
            self.addr,
            &format!("/ws?room={}", room.0),
            &member.ip,
            &page,
        )?;
        send_bin(
            &mut ws,
            "watch_hello",
            &encode(&ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: SIM_ID,
                room: room.clone(),
                resume_seq: None,
            }),
        )?;
        let nonce = recv_room(&mut ws, "watch_challenge", |m| match m {
            ServerMsg::WatchChallenge { nonce } => Some(nonce),
            _ => None,
        })?;
        send_bin(
            &mut member.ws,
            "watch_sign_request",
            &encode(&PartyClientMsg::SignWatch {
                room: room.clone(),
                nonce,
            }),
        )?;
        let proof = recv_party(
            &mut member.ws,
            "watch_sign_proof",
            IO_TIMEOUT,
            |m| match m {
                PartyServerMsg::WatchProof {
                    member,
                    name,
                    mac,
                    nonce: n,
                    room: r,
                } if n == nonce && r == *room => Some(ClientMsg::WatchProof { member, name, mac }),
                _ => None,
            },
        )?;
        send_bin(&mut ws, "watch_proof", &encode(&proof))?;
        recv_room(&mut ws, "watch_welcome", |m| {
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
        send_bin(&mut ws, "watch_ping", &encode(&ClientMsg::Ping))?;
        recv_room(&mut ws, "watch_pong", |m| {
            matches!(m, ServerMsg::Pong).then_some(())
        })?;
        Ok(ws)
    }

    fn run_match(
        &mut self,
        seats: usize,
        mode: MatchMode,
        party: Option<&mut Vec<PartyMember>>,
        stats: &mut WaveStats,
        obs_history: &mut impl FnMut() -> usize,
    ) -> Result<(), String> {
        let host_ip = self.next_ip();
        let room = RoomCode(post_json_str(self.addr, "/api/rooms", &host_ip, "room")?);
        stats.rooms_created += 1;

        let mut players = Vec::with_capacity(seats);
        for i in 0..seats {
            let ip = if i == 0 {
                host_ip.clone()
            } else {
                self.next_ip()
            };
            let (p, join_us) = self.join_player(&room, &ip, &format!("P{i}"), None, None)?;
            stats.join_us.push(join_us);
            players.push(p);
        }

        // Upload a 2–8 KiB map blob and start the match.
        let blob_len = self.rng.range(2048, 8192);
        let mut blob = vec![0u8; blob_len];
        for (i, b) in blob.iter_mut().enumerate() {
            *b = ((self.rng.next_u64() as usize ^ i) & 0xff) as u8;
        }
        let level = BlobHash::of(&blob);
        for (i, chunk) in blob.chunks(proto::room::BLOB_CHUNK).enumerate() {
            send_bin(
                &mut players[0].ws,
                "lobby_blob",
                &encode(&ClientMsg::Blob {
                    hash: level,
                    offset: (i * proto::room::BLOB_CHUNK) as u32,
                    bytes: chunk.to_vec(),
                }),
            )?;
        }
        let mut cfg = MatchConfig::duel();
        cfg.mode = mode;
        send_bin(
            &mut players[0].ws,
            "lobby_set_config",
            &encode(&ClientMsg::Lobby(LobbyOp::SetConfig(cfg))),
        )?;
        send_bin(
            &mut players[0].ws,
            "lobby_set_level",
            &encode(&ClientMsg::Lobby(LobbyOp::SetLevel(level))),
        )?;
        for p in &mut players {
            recv_room(&mut p.ws, "lobby_wait_level", |m| {
                matches!(m, ServerMsg::LobbyState(l) if l.level == Some(level) && l.config.mode == mode)
                    .then_some(())
            })?;
            send_bin(
                &mut p.ws,
                "lobby_level_ok",
                &encode(&ClientMsg::Lobby(LobbyOp::LevelOk { level, spawns: 6 })),
            )?;
            if mode != MatchMode::Sandbox {
                send_bin(
                    &mut p.ws,
                    "lobby_set_ready",
                    &encode(&ClientMsg::Lobby(LobbyOp::SetReady(true))),
                )?;
            }
        }
        if mode == MatchMode::Sandbox {
            recv_room(&mut players[0].ws, "lobby_wait_open_ack", |m| {
                matches!(m, ServerMsg::LobbyState(l) if l.seats.iter().any(|s| s.level_ack == LevelAck::Ok))
                    .then_some(())
            })?;
            send_bin(
                &mut players[0].ws,
                "lobby_start_open",
                &encode(&ClientMsg::Lobby(LobbyOp::StartOpenSession)),
            )?;
        } else {
            recv_room(&mut players[0].ws, "lobby_wait_all_ready", |m| {
                matches!(
                    m,
                    ServerMsg::LobbyState(l)
                        if l.seats.len() == seats
                            && l.seats.iter().all(|s| s.ready && s.level_ack == LevelAck::Ok)
                )
                .then_some(())
            })?;
            send_bin(
                &mut players[0].ws,
                "lobby_start",
                &encode(&ClientMsg::Lobby(LobbyOp::Start)),
            )?;
        }
        let mut match_seed = 0u64;
        for p in &mut players {
            match_seed = recv_room(&mut p.ws, "match_wait_start", |m| match m {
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
        }

        // Watchers come and go on turn and Live matches when a party is present.
        let mut watchers = Vec::new();
        if mode != MatchMode::Sandbox
            && let Some(members) = party
            && members.len() >= 2
        {
            send_bin(
                &mut players[0].ws,
                "watch_want_ticket",
                &encode(&ClientMsg::WantWatchTicket),
            )?;
            let ticket: WatchTicket = recv_room(&mut players[0].ws, "watch_ticket", |m| match m {
                ServerMsg::WatchTicket(t) => Some(t),
                _ => None,
            })?;
            send_bin(
                &mut members[0].ws,
                "party_announce_game",
                &encode(&PartyClientMsg::AnnounceActivity {
                    kind: ActivityKind::Game,
                    room: room.clone(),
                    replacing: None,
                }),
            )?;
            send_bin(
                &mut members[0].ws,
                "party_offer_watch",
                &encode(&PartyClientMsg::OfferWatch {
                    room: room.clone(),
                    ticket,
                }),
            )?;
            recv_party(
                &mut members[1].ws,
                "party_wait_watchable",
                IO_TIMEOUT,
                |m| matches!(m, PartyServerMsg::State(s) if s.watchable).then_some(()),
            )?;
            let w1 = self.open_watcher(&room, &mut members[1])?;
            stats.watchers_joined += 1;
            w1.close();
            let w_idx = if members.len() > 2 { 2 } else { 1 };
            let w2 = self.open_watcher(&room, &mut members[w_idx])?;
            stats.watchers_joined += 1;
            watchers.push(w2);
        }

        match mode {
            MatchMode::FreeForAll => {
                let active = (match_seed % seats as u64) as usize;
                let active_seat = players[active].seat;
                let t0 = Instant::now();
                send_bin(
                    &mut players[active].ws,
                    "ffa_turn0_send",
                    &encode(&ClientMsg::Input {
                        turn: 0,
                        seat: active_seat,
                        frames: Frames::encode(&[TickInput {
                            buttons: 1,
                            aim: 450,
                            act: None,
                        }]),
                    }),
                )?;
                for p in &mut players {
                    recv_room(&mut p.ws, "ffa_turn0_recv", |m| {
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

                let next = (active + 1) % seats;
                let next_seat = players[next].seat;
                let turn0_hash = TurnHash {
                    turn: 0,
                    tick: 12,
                    hash: 0x1111_2222_3333_4444 ^ match_seed,
                    next_seat: Some(next_seat),
                };
                for p in &mut players {
                    send_bin(
                        &mut p.ws,
                        "ffa_turn0_hash",
                        &encode(&ClientMsg::TurnHash(turn0_hash)),
                    )?;
                }

                // Mid-match reload with SeatToken + resume_seq. Re-send TurnHash(0) from the
                // returning socket (as a real client does after replaying turn 0): if `abort()`
                // or the superseding `Hello` beat `old`'s TurnHash(0) into the room task on a
                // loaded machine, this completes quorum; otherwise RoomCore ignores the duplicate.
                if seats >= 2 && self.rng.chance(2, 3) {
                    let target = (next + 1) % seats;
                    let old = players.remove(target);
                    let (tok, ip, name) = (old.token, old.ip, old.name);
                    old.ws.abort();
                    let (mut back, join_us) =
                        self.join_player(&room, &ip, &name, Some(tok), Some(0))?;
                    send_bin(
                        &mut back.ws,
                        "ffa_turn0_hash_after_reload",
                        &encode(&ClientMsg::TurnHash(turn0_hash)),
                    )?;
                    stats.join_us.push(join_us);
                    stats.reloads += 1;
                    players.insert(target, back);
                }

                let t1 = Instant::now();
                send_bin(
                    &mut players[next].ws,
                    "ffa_turn1_send",
                    &encode(&ClientMsg::Input {
                        turn: 1,
                        seat: next_seat,
                        frames: Frames::encode(&[TickInput {
                            buttons: 2,
                            aim: 900,
                            act: None,
                        }]),
                    }),
                )?;
                for p in &mut players {
                    recv_room(&mut p.ws, "ffa_turn1_recv", |m| {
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

                if seats >= 3 && self.rng.chance(1, 2) {
                    players.pop().unwrap().ws.abort();
                    stats.silent_drops += 1;
                }
                for p in &mut players {
                    send_bin(
                        &mut p.ws,
                        "ffa_turn1_hash",
                        &encode(&ClientMsg::TurnHash(TurnHash {
                            turn: 1,
                            tick: 24,
                            hash: 0x5555_6666_7777_8888 ^ match_seed,
                            next_seat: None,
                        })),
                    )?;
                }
            }
            MatchMode::Live => {
                let mut last_tick = 0u32;
                for step in 0..3u16 {
                    let aim = 100 + step * 7;
                    let t0 = Instant::now();
                    for p in &mut players {
                        let seat = p.seat;
                        send_bin(
                            &mut p.ws,
                            &format!("live_step{step}_send"),
                            &encode(&ClientMsg::LiveInput {
                                seat,
                                frames: Frames::encode(&[TickInput {
                                    buttons: 0,
                                    aim,
                                    act: None,
                                }]),
                            }),
                        )?;
                    }
                    for p in &mut players {
                        let ft =
                            recv_room(&mut p.ws, &format!("live_step{step}_recv"), |m| match m {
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
                    stats.peak_history_bytes = stats.peak_history_bytes.max(obs_history());

                    if step == 1 && seats >= 2 && self.rng.chance(2, 3) {
                        let old = players.pop().unwrap();
                        let (tok, ip, name) = (old.token, old.ip, old.name);
                        old.ws.abort();
                        let (back, join_us) =
                            self.join_player(&room, &ip, &name, Some(tok), Some(0))?;
                        stats.join_us.push(join_us);
                        stats.reloads += 1;
                        players.push(back);
                    }
                }
                if seats >= 3 && self.rng.chance(1, 2) {
                    players.pop().unwrap().ws.abort();
                    stats.silent_drops += 1;
                }
                for p in &mut players {
                    send_bin(
                        &mut p.ws,
                        "live_end_hash",
                        &encode(&ClientMsg::LiveHash(LiveHash {
                            tick: last_tick.max(proto::BUNDLE_TICKS),
                            hash: 0x9999_AAAA_BBBB_CCCC ^ match_seed,
                            ended: true,
                            outcome: Some(Outcome::Win(TeamId(0))),
                            tally: Some(LiveTally {
                                knockouts: 2,
                                taken: 1,
                            }),
                        })),
                    )?;
                }
            }
            MatchMode::Sandbox => {
                let aim = 321u16;
                let host_seat = players[0].seat;
                let t0 = Instant::now();
                send_bin(
                    &mut players[0].ws,
                    "sandbox_input_send",
                    &encode(&ClientMsg::LiveInput {
                        seat: host_seat,
                        frames: Frames::encode(&[TickInput {
                            buttons: 0,
                            aim,
                            act: None,
                        }]),
                    }),
                )?;
                recv_room(&mut players[0].ws, "sandbox_input_recv", |m| {
                    matches!(m, ServerMsg::Log { entry: LogEntry::Bundle { inputs, .. }, .. }
                        if inputs.first().is_some_and(|f| f.decode().any(|t| t.aim == aim)))
                    .then_some(())
                })?;
                stats.input_us.push(t0.elapsed().as_micros() as u64);
                stats.peak_history_bytes = stats.peak_history_bytes.max(obs_history());
                if seats >= 2 {
                    let s1 = players[1].seat;
                    send_bin(
                        &mut players[1].ws,
                        "sandbox_leave_seat",
                        &encode(&ClientMsg::LeaveSeat(s1)),
                    )?;
                }
            }
            _ => unreachable!("unused match mode"),
        }

        // Flush final room message before closing sockets.
        send_bin(
            &mut players[0].ws,
            "room_flush_ping",
            &encode(&ClientMsg::Ping),
        )?;
        recv_room(&mut players[0].ws, "room_flush_pong", |m| {
            matches!(m, ServerMsg::Pong).then_some(())
        })?;

        for w in watchers {
            w.close();
        }
        for (idx, p) in players.into_iter().enumerate() {
            if idx % 2 == 1 {
                p.ws.abort();
                stats.silent_drops += 1;
            } else {
                p.ws.close();
            }
        }
        Ok(())
    }

    /// Two players, a map of their own, and both are gone. `Err((true, _))`: the relay made no room.
    /// `Err((false, _))`: it did, but didn't take the map.
    #[allow(dead_code)] // Only for [`run_child_abandoned`].
    fn abandon_lobby(&mut self, map_bytes: usize) -> Result<(), (bool, String)> {
        let host_ip = self.next_ip();
        let code =
            post_json_str(self.addr, "/api/rooms", &host_ip, "room").map_err(|e| (true, e))?;
        let room = RoomCode(code);
        let fail = |e: String| (false, e);
        let (mut host, _) =
            (self.join_player(&room, &host_ip, "Mara", None, None)).map_err(fail)?;
        let ip = self.next_ip();
        let (friend, _) = (self.join_player(&room, &ip, "Ben", None, None)).map_err(fail)?;
        let map: Vec<u8> = (0..map_bytes.div_ceil(8))
            .flat_map(|_| self.rng.next_u64().to_le_bytes())
            .take(map_bytes)
            .collect();
        let hash = BlobHash::of(&map);
        for (i, chunk) in map.chunks(proto::room::BLOB_CHUNK).enumerate() {
            let piece = ClientMsg::Blob {
                hash,
                offset: (i * proto::room::BLOB_CHUNK) as u32,
                bytes: chunk.to_vec(),
            };
            send_bin(&mut host.ws, "abandoned_map", &encode(&piece)).map_err(fail)?;
        }
        let level = ClientMsg::Lobby(LobbyOp::SetLevel(hash));
        send_bin(&mut host.ws, "abandoned_level", &encode(&level)).map_err(fail)?;
        // An error before it means that the map didn't fit.
        let taken = recv_room(&mut host.ws, "abandoned_wait", |m| match m {
            ServerMsg::Error { code } => Some(Err(format!("{code:?}"))),
            ServerMsg::LobbyState(l) if l.level == Some(hash) => Some(Ok(())),
            _ => None,
        });
        host.ws.abort();
        friend.ws.abort();
        taken.and_then(|r| r).map_err(fail)
    }

    pub fn run_cycle(
        &mut self,
        stats: &mut WaveStats,
        obs_history: &mut impl FnMut() -> usize,
    ) -> Result<(), String> {
        let leader_ip = self.next_ip();
        let party_code = PartyCode(post_json_str(
            self.addr,
            "/api/parties",
            &leader_ip,
            "party",
        )?);
        stats.parties_created += 1;

        let party_size = self.rng.range(2, 5);
        let mut members = Vec::with_capacity(party_size);
        for i in 0..party_size {
            let ip = if i == 0 {
                leader_ip.clone()
            } else {
                self.next_ip()
            };
            members.push(self.join_party_member(&party_code, &ip, &format!("Friend{i}"), None)?);
        }
        send_bin(
            &mut members[0].ws,
            "party_set_presence",
            &encode(&PartyClientMsg::SetPresence(Presence::InLab)),
        )?;
        if members.len() >= 2 && self.rng.chance(1, 2) {
            let old = members.remove(1);
            let (tok, ip, name) = (old.token, old.ip, old.name);
            old.ws.abort();
            let back = self.join_party_member(&party_code, &ip, &name, Some(tok))?;
            stats.reloads += 1;
            members.insert(1, back);
        }

        let seats = self.rng.range(2, 7);
        let rematches = self.rng.range(1, 3);
        for r in 0..=rematches {
            let mode = match self.rng.range(0, 5) {
                0 | 1 => MatchMode::FreeForAll,
                2 | 3 => MatchMode::Live,
                _ => MatchMode::Sandbox,
            };
            let party_opt = if r == 0 { Some(&mut members) } else { None };
            self.run_match(seats, mode, party_opt, stats, obs_history)?;
        }

        if members.len() >= 3 && self.rng.chance(1, 3) {
            let victim = members.last().unwrap().id;
            send_bin(
                &mut members[0].ws,
                "party_kick_send",
                &encode(&PartyClientMsg::Kick(victim)),
            )?;
            let mut kicked = members.pop().unwrap();
            let _ = recv_party(
                &mut kicked.ws,
                "party_kick_wait",
                Duration::from_secs(2),
                |m| matches!(m, PartyServerMsg::Kicked).then_some(()),
            );
        }
        for (idx, mut m) in members.into_iter().enumerate() {
            if idx == 0 {
                let _ = send_bin(&mut m.ws, "party_leave", &encode(&PartyClientMsg::Leave));
                m.ws.close();
            } else {
                m.ws.abort();
                stats.silent_drops += 1;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Process, FD, /healthz telemetry + child-process runner

#[derive(Clone, Debug, Default)]
pub struct ProcSample {
    pub vm_rss_kib: u64,
    pub vm_data_kib: u64,
    pub vm_hwm_kib: u64,
    pub threads: u64,
    pub open_fds: usize,
    pub open_sockets: usize,
}

pub fn sample_proc(pid_str: &str) -> ProcSample {
    let mut out = ProcSample::default();
    if let Ok(status) = std::fs::read_to_string(format!("/proc/{pid_str}/status")) {
        for line in status.lines() {
            let mut parts = line.split_whitespace();
            let (Some(k), Some(v)) = (parts.next(), parts.next().and_then(|s| s.parse().ok()))
            else {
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
    if let Ok(entries) = std::fs::read_dir(format!("/proc/{pid_str}/fd")) {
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

pub fn healthz(addr: SocketAddr) -> Result<BTreeMap<String, String>, String> {
    let (status, body) = http_req(addr, "GET", "/healthz", None)?;
    if status != 200 {
        return Err(format!("/healthz status={status} body={body}"));
    }
    Ok(body
        .split_whitespace()
        .filter_map(|tok| tok.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect())
}

pub fn healthz_u64(m: &BTreeMap<String, String>, key: &str) -> u64 {
    m.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn pct(samples: &[u64], p: f64) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut v = samples.to_vec();
    v.sort_unstable();
    v[((v.len() - 1) as f64 * p).round() as usize]
}

pub fn slope_per_100(points: &[(f64, f64)]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    let n = points.len() as f64;
    let mx = points.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let my = points.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for &(x, y) in points {
        let dx = x - mx;
        num += dx * (y - my);
        den += dx * dx;
    }
    if den == 0.0 { 0.0 } else { (num / den) * 100.0 }
}

struct ChildGuard {
    child: Child,
    dir: PathBuf,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("bind port: {e}"))
}

/// The unmodified relay as a process of its own, so that its memory is only its own.
fn start_child(relay_bin: &Path, seed: u64) -> Result<(ChildGuard, SocketAddr), String> {
    let port = free_port()?;
    let internal_port = free_port()?;
    let dir = std::env::temp_dir().join(format!(
        "artificers-relay-evening-{}-{seed}-{port}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir: {e}"))?;
    let log = std::fs::File::create(dir.join("relay.log")).map_err(|e| format!("log: {e}"))?;
    let mut child = Command::new(relay_bin)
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
        .map_err(|e| format!("spawn {}: {e}", relay_bin.display()))?;
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

    let boot = Instant::now();
    while healthz(addr).is_err() {
        if let Some(st) = child.try_wait().map_err(|e| format!("try_wait: {e}"))? {
            let text = std::fs::read_to_string(dir.join("relay.log")).unwrap_or_default();
            return Err(format!("relay exited early ({st}): {text}"));
        }
        if boot.elapsed() > IO_TIMEOUT {
            let _ = child.kill();
            return Err("timed out waiting for localhost relay /healthz".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok((ChildGuard { child, dir }, addr))
}

pub fn run_child_evening(
    relay_bin: &Path,
    seed: u64,
    waves: usize,
    cycles_per_wave: usize,
) -> Result<(), String> {
    let (guard, addr) = start_child(relay_bin, seed)?;
    let pid_str = guard.child.id().to_string();

    let init = sample_proc(&pid_str);
    eprintln!(
        "=== relay_evening child-process pid={pid_str} addr={addr} seed={seed} waves={waves} cycles_per_wave={cycles_per_wave} ==="
    );
    eprintln!(
        "wave=0 rooms_cum=0 parties_cum=0 rss_kib={} data_kib={} hwm_kib={} threads={} fds={} sockets={}",
        init.vm_rss_kib,
        init.vm_data_kib,
        init.vm_hwm_kib,
        init.threads,
        init.open_fds,
        init.open_sockets
    );

    let mut driver = EveningDriver::new(addr, seed);
    let (mut total_rooms, mut total_parties) = (0usize, 0usize);
    let (mut rss_pts, mut data_pts, mut sock_pts, mut fd_pts) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for wave in 1..=waves {
        let mut stats = WaveStats::default();
        let mut peak_rooms = 0;
        for _ in 0..cycles_per_wave {
            driver.run_cycle(&mut stats, &mut || 0)?;
            peak_rooms = peak_rooms.max(healthz_u64(&healthz(addr)?, "rooms"));
        }
        total_rooms += stats.rooms_created;
        total_parties += stats.parties_created;

        let expire = Instant::now();
        let hz = loop {
            let h = healthz(addr)?;
            if healthz_u64(&h, "rooms") == 0
                && healthz_u64(&h, "parties") == 0
                && healthz_u64(&h, "sockets") == 0
            {
                break h;
            }
            if expire.elapsed() > EXPIRY_TIMEOUT {
                return Err(format!("child wave {wave} did not expire: {h:?}"));
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        std::thread::sleep(Duration::from_millis(250));
        let p = sample_proc(&pid_str);
        eprintln!(
            "wave={wave} peak_rooms={peak_rooms} expired_after_s={} rooms_cum={total_rooms} parties_cum={total_parties} watchers={} reloads={} drops={} rss_kib={} data_kib={} hwm_kib={} threads={} fds={} sockets={} hz_rooms={} hz_parties={} hz_sockets={} join_p50_us={} join_p99_us={} input_p50_us={} input_p99_us={}",
            expire.elapsed().as_secs(),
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
        if wave >= 2 || waves <= 2 {
            rss_pts.push((total_rooms as f64, p.vm_rss_kib as f64));
            data_pts.push((total_rooms as f64, p.vm_data_kib as f64));
            sock_pts.push((total_rooms as f64, p.open_sockets as f64));
            fd_pts.push((total_rooms as f64, p.open_fds as f64));
        }
    }

    eprintln!(
        "summary child seed={seed} total_rooms={total_rooms} total_parties={total_parties} rss_kib_per_100_rooms={:.1} data_kib_per_100_rooms={:.1} sockets_per_100_rooms={:.2} fds_per_100_rooms={:.2}",
        slope_per_100(&rss_pts),
        slope_per_100(&data_pts),
        slope_per_100(&sock_pts),
        slope_per_100(&fd_pts),
    );
    Ok(())
}

/// Lobbies made one after the other, whose two players then vanish without a word.
#[allow(dead_code)] // The example in `harness` shares this file and has no use for it.
pub struct Abandoned {
    pub every: Duration,
    pub during: Duration,
    /// Size of each lobby's own map.
    pub map_bytes: usize,
}

/// What a relay needs for abandoned lobbies, and whether it gives everything back.
#[allow(dead_code)]
pub fn run_child_abandoned(relay_bin: &Path, seed: u64, plan: &Abandoned) -> Result<(), String> {
    let (guard, addr) = start_child(relay_bin, seed)?;
    let pid = guard.child.id().to_string();
    let mut driver = EveningDriver::new(addr, seed);
    let before = sample_proc(&pid);
    let began = Instant::now();
    let (mut made, mut no_room, mut no_map) = (0u64, 0u64, 0u64);
    let (mut peak_rooms, mut peak_rss, mut next_line) = (0, 0, 0);
    let mut last_trouble = String::new();
    let mut look = |made: u64, no_room: u64, no_map: u64| -> Result<u64, String> {
        let rooms = healthz_u64(&healthz(addr)?, "rooms");
        let rss = sample_proc(&pid).vm_rss_kib;
        peak_rooms = peak_rooms.max(rooms);
        peak_rss = peak_rss.max(rss);
        let at = began.elapsed().as_secs();
        if at >= next_line {
            next_line = at + 30;
            eprintln!(
                "at_s={at} made={made} no_room={no_room} no_map={no_map} rooms={rooms} rss_kib={rss}"
            );
        }
        Ok(rooms)
    };
    while began.elapsed() < plan.during {
        let due = began + plan.every * (made + no_room) as u32;
        while Instant::now() < due {
            look(made, no_room, no_map)?;
            std::thread::sleep(
                Duration::from_millis(250).min(due.saturating_duration_since(Instant::now())),
            );
        }
        match driver.abandon_lobby(plan.map_bytes) {
            Ok(()) => made += 1,
            Err((true, _)) => no_room += 1,
            Err((false, why)) => {
                made += 1;
                no_map += 1;
                last_trouble = why;
            }
        }
        look(made, no_room, no_map)?;
    }
    let stopped = Instant::now();
    while look(made, no_room, no_map)? > 0 {
        if stopped.elapsed() > Duration::from_secs(720) {
            return Err("the lobbies never closed".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let closed_after = stopped.elapsed().as_secs();
    std::thread::sleep(Duration::from_secs(2));
    let hz = healthz(addr)?;
    let after = sample_proc(&pid);
    eprintln!(
        "summary abandoned map_bytes={} every_ms={} made={made} no_room={no_room} no_map={no_map} peak_rooms={peak_rooms} rss_before_kib={} peak_rss_kib={peak_rss} hwm_kib={} rss_after_kib={} closed_after_s={closed_after} rooms={} sockets={} fds_before={} fds_after={} last_trouble={last_trouble:?}",
        plan.map_bytes,
        plan.every.as_millis(),
        before.vm_rss_kib,
        after.vm_hwm_kib,
        after.vm_rss_kib,
        healthz_u64(&hz, "rooms"),
        healthz_u64(&hz, "sockets"),
        before.open_fds,
        after.open_fds,
    );
    if healthz_u64(&hz, "sockets") > 0 || after.open_sockets > before.open_sockets + 1 {
        return Err(format!("sockets left: {hz:?}, {after:?}"));
    }
    Ok(())
}

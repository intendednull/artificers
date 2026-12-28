//! Integration tests for independent file, map floor, and late-join snapshot budgets.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use net::{
    BlobStore, MatchFactory, Session, SessionConfig, SessionEvent, SessionState, Transport,
    TransportEvent, TransportKind, WsNative,
};
use proto::room::BLOB_CHUNK;
use proto::testkit::{FakeRules, FakeSim};
use proto::{
    BlobHash, ClientMsg, ConnId, ErrorCode, LevelAck, LobbyOp, LockstepSim, MatchConfig, MatchMode,
    MatchStart, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, ServerMsg,
    decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};

const SIM_ID: u64 = 1;
const SNAP_MAGIC: [u8; 4] = *b"SBOK";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-storage-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, tag: &str) -> Relay {
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir(tag),
            machine_id: format!("m-{tag}"),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    relay.set_trust_fly_client_ip(true);
    relay
}

fn create_room_for_ip(addr: SocketAddr, client_ip: &str) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST /api/rooms HTTP/1.1\r\nHost: {addr}\r\nFly-Client-IP: {client_ip}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let body = String::from_utf8(buf[end + 4..].to_vec()).unwrap();
    let code = body
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    assert_eq!(code.len(), 6, "{body}");
    code
}

struct SnapFactory;

impl MatchFactory<FakeSim> for SnapFactory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        !bytes.is_empty()
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<FakeSim, String> {
        if blobs.get(start.level).is_none() {
            return Err("missing level".into());
        }
        Ok(FakeSim::from_start(start, FakeRules::default()))
    }

    fn encode_snapshot(&mut self, sim: &FakeSim) -> Option<Vec<u8>> {
        let mut raw = Vec::with_capacity(64);
        raw.extend_from_slice(&SNAP_MAGIC);
        raw.extend_from_slice(&sim.snapshot());
        Some(raw)
    }

    fn restore_snapshot(&mut self, compressed: &[u8]) -> Result<FakeSim, String> {
        if compressed.len() < 4 || compressed[..4] != SNAP_MAGIC {
            return Err("bad snapshot header".into());
        }
        FakeSim::restore(&compressed[4..])
    }
}

fn connect_raw(addr: SocketAddr, room: &str, name: &str) -> WsNative {
    let mut ws = WsNative::connect(&format!("ws://{addr}/ws?room={room}"));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ws.poll() {
            Some(TransportEvent::Open) => break,
            Some(TransportEvent::Closed(why)) => panic!("closed before open: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "ws open timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    ws.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: RoomCode(room.into()),
        token: None,
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    }))
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ws.poll() {
            Some(TransportEvent::Message(b)) => {
                if matches!(decode_server(&b), Ok(ServerMsg::Welcome { .. })) {
                    return ws;
                }
            }
            Some(TransportEvent::Closed(why)) => panic!("closed before welcome: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "welcome timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

/// Uploads one blob on `ws` and fences with `Ping`/`Pong`. Returns `Ok(())` if accepted,
/// or `Err(code)` if the room answered with an error.
fn upload_blob_fenced(ws: &mut WsNative, bytes: &[u8]) -> Result<(), ErrorCode> {
    let hash = BlobHash::of(bytes);
    let mut offset = 0u32;
    for chunk in bytes.chunks(BLOB_CHUNK) {
        ws.send(&encode(&ClientMsg::Blob {
            hash,
            offset,
            bytes: chunk.to_vec(),
        }))
        .unwrap();
        offset += chunk.len() as u32;
    }
    ws.send(&encode(&ClientMsg::Ping)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut err = None;
    loop {
        match ws.poll() {
            Some(TransportEvent::Message(b)) => match decode_server(&b).unwrap() {
                ServerMsg::Error { code } => err = Some(code),
                ServerMsg::Pong => {
                    return match err {
                        Some(code) => Err(code),
                        None => Ok(()),
                    };
                }
                _ => {}
            },
            Some(TransportEvent::Closed(why)) => panic!("closed during upload: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "upload pong timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

fn adopt_room(internal_addr: SocketAddr, code: &str, body: &[u8]) -> u16 {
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
    let line = String::from_utf8_lossy(&resp);
    line.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0)
}

fn export_room_with_blobs(code: &str, seed: u8, sizes: &[usize]) -> Vec<u8> {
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
    for (idx, &len) in sizes.iter().enumerate() {
        let mut bytes = vec![seed.wrapping_mul(17).wrapping_add(idx as u8); len];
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

fn fill_shared_file_budget(internal_addr: SocketAddr) {
    let mut hit_limit = false;
    for room_idx in 0..8u8 {
        let code = format!("F{room_idx:05}");
        let body = export_room_with_blobs(&code, room_idx, &[1 << 20; 8]);
        let status = adopt_room(internal_addr, &code, &body);
        if status == 503 {
            // Fill any remaining shared pool below 8 MiB down to < 16 KiB.
            for (step_idx, (size, max_tries)) in [
                (1 << 20, 8u8),
                (512 << 10, 4),
                (256 << 10, 4),
                (128 << 10, 8),
                (64 << 10, 2),
                (32 << 10, 2),
                (16 << 10, 2),
            ]
            .into_iter()
            .enumerate()
            {
                for sub in 0..max_tries {
                    let sub_code = format!("S{step_idx}{sub:04}");
                    let sub_body = export_room_with_blobs(
                        &sub_code,
                        100 + (step_idx as u8) * 16 + sub,
                        &[size],
                    );
                    if adopt_room(internal_addr, &sub_code, &sub_body) != 200 {
                        break;
                    }
                }
            }
            hit_limit = true;
            break;
        }
        assert_eq!(status, 200, "unexpected adopt status {status} for {code}");
    }
    assert!(hit_limit, "shared file budget should reach capacity");
}

fn make_session(
    addr: SocketAddr,
    room: &str,
    name: &str,
    token: Option<proto::SeatToken>,
) -> Session<WsNative, FakeSim, SnapFactory> {
    let mut cfg = SessionConfig::new(
        RoomCode(room.into()),
        name,
        Role::Player,
        SIM_ID,
        TransportKind::Relay,
    );
    cfg.token = token;
    let url = format!("ws://{addr}/ws?room={room}");
    Session::new(cfg, Box::new(move || WsNative::connect(&url)), SnapFactory)
}

fn pump_until(
    t0: Instant,
    sessions: &mut [&mut Session<WsNative, FakeSim, SnapFactory>],
    timeout: Duration,
    mut done: impl FnMut(&mut [&mut Session<WsNative, FakeSim, SnapFactory>]) -> bool,
) {
    let deadline = Instant::now() + timeout;
    loop {
        let now = t0.elapsed().as_millis() as u64;
        for s in sessions.iter_mut() {
            s.pump(now);
            if let Some(ls) = s.lockstep_mut() {
                ls.advance(256, &mut Vec::new());
            }
            s.flush();
        }
        if done(sessions) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for condition");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn live_reconnect_succeeds_when_shared_files_are_full() {
    let rt = runtime();
    let relay = start_relay(&rt, "live-full");
    // Require donor snapshots after 6 live ticks so a late/reloading Lab player uses snapshot sync.
    relay.set_live_timings(6, 2_000, 10_000, 30_000);
    let addr = relay.addr;
    let t0 = Instant::now();

    let live_code = create_room_for_ip(addr, "192.0.2.1");
    let mut p1 = make_session(addr, &live_code, "Ada", None);
    let mut p2 = make_session(addr, &live_code, "Bo", None);

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(5), |ss| {
        ss[0].state() == &SessionState::Lobby
            && ss[1].state() == &SessionState::Lobby
            && ss[0].lobby().is_some_and(|l| l.seats.len() == 2)
    });

    // Both connect at once and the first to arrive is the admin, whichever that is. Only the admin
    // may choose the map and start, so this test used to wait in vain now and then.
    let mut guest = "Bo";
    if !p1.is_admin() {
        std::mem::swap(&mut p1, &mut p2);
        guest = "Ada";
    }
    assert!(p1.is_admin());

    let live_map = vec![0x2A; 16 << 10];
    let live_hash = p1.set_level(live_map).unwrap();
    p1.lobby_op(LobbyOp::SetConfig(MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }))
    .unwrap();

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(5), |ss| {
        ss[0].blobs().get(live_hash).is_some()
            && ss[1].blobs().get(live_hash).is_some()
            && ss[0].lobby().is_some_and(|l| {
                l.level == Some(live_hash)
                    && l.seats.iter().all(|s| s.level_ack == LevelAck::Ok)
                    && l.config.mode == MatchMode::Sandbox
            })
    });
    p1.start_open_session().unwrap();

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(10), |ss| {
        ss[0]
            .lockstep()
            .is_some_and(|ls| ls.sim().tick_count() >= 20)
            && ss[1]
                .lockstep()
                .is_some_and(|ls| ls.sim().tick_count() >= 20)
    });

    let p2_token = p2.token().cloned().expect("p2 seat token");
    drop(p2);

    pump_until(t0, &mut [&mut p1], Duration::from_secs(5), |ss| {
        ss[0]
            .lockstep()
            .is_some_and(|ls| ls.sim().tick_count() >= 30)
    });

    fill_shared_file_budget(relay.internal_addr);

    let mut p2_back = make_session(addr, &live_code, guest, Some(p2_token));
    let mut restored = false;
    pump_until(
        t0,
        &mut [&mut p1, &mut p2_back],
        Duration::from_secs(6),
        |ss| {
            for ev in ss[1].drain_events() {
                if matches!(ev, SessionEvent::SnapshotRestored { .. }) {
                    restored = true;
                }
            }
            restored
                && ss[1]
                    .lockstep()
                    .is_some_and(|ls| ls.sim().tick_count() >= 30)
        },
    );
    assert!(restored, "returning player should restore via snapshot");
}

#[test]
fn new_room_uploads_normal_map_when_shared_files_are_full() {
    let rt = runtime();
    let relay = start_relay(&rt, "map-full");
    let addr = relay.addr;

    fill_shared_file_budget(relay.internal_addr);

    let map_code = create_room_for_ip(addr, "192.0.2.99");
    let mut host = connect_raw(addr, &map_code, "Host");
    let mut guest = connect_raw(addr, &map_code, "Guest");
    let normal_map = vec![0x5C; 32 << 10];
    let normal_hash = BlobHash::of(&normal_map);
    upload_blob_fenced(&mut host, &normal_map)
        .expect("new room should still upload a normal map within its floor");
    host.send(&encode(&ClientMsg::Lobby(LobbyOp::SetLevel(normal_hash))))
        .unwrap();

    let mut received = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match guest.poll() {
            Some(TransportEvent::Message(b)) => {
                if let Ok(ServerMsg::Blob {
                    hash,
                    offset,
                    bytes,
                }) = decode_server(&b)
                    && hash == normal_hash
                {
                    assert_eq!(offset as usize, received.len());
                    received.extend_from_slice(&bytes);
                    if received.len() == normal_map.len() {
                        break;
                    }
                }
            }
            Some(TransportEvent::Closed(why)) => panic!("guest closed: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "guest map delivery timeout");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    assert_eq!(BlobHash::of(&received), normal_hash);

    // Uploads beyond the per-room floor are still bounded while shared storage is full.
    let large_extra = vec![0x7E; 128 << 10];
    assert_eq!(
        upload_blob_fenced(&mut host, &large_extra),
        Err(ErrorCode::TooLarge)
    );
}

macro_rules! again { ($($n:ident)*) => { $(#[test] fn $n() { live_reconnect_succeeds_when_shared_files_are_full(); })* } }
again!{whole_0 whole_1 whole_2 whole_3 whole_4 whole_5 whole_6 whole_7 whole_8 whole_9 whole_10 whole_11 whole_12 whole_13 whole_14 whole_15 whole_16 whole_17 whole_18 whole_19 whole_20 whole_21 whole_22 whole_23 whole_24 whole_25 whole_26 whole_27 whole_28 whole_29 whole_30 whole_31 whole_32 whole_33 whole_34 whole_35 whole_36 whole_37 whole_38 whole_39 whole_40 whole_41 whole_42 whole_43 whole_44 whole_45 whole_46 whole_47 whole_48 whole_49 whole_50 whole_51 whole_52 whole_53 whole_54 whole_55 whole_56 whole_57 whole_58 whole_59 whole_60 whole_61 whole_62 whole_63 whole_64 whole_65 whole_66 whole_67 whole_68 whole_69 whole_70 whole_71 whole_72 whole_73 whole_74 whole_75 whole_76 whole_77 whole_78 whole_79 whole_80 whole_81 whole_82 whole_83 whole_84 whole_85 whole_86 whole_87 whole_88 whole_89 whole_90 whole_91 whole_92 whole_93 whole_94 whole_95 whole_96 whole_97 whole_98 whole_99 whole_100 whole_101 whole_102 whole_103 whole_104 whole_105 whole_106 whole_107 whole_108 whole_109 whole_110 whole_111 whole_112 whole_113 whole_114 whole_115 whole_116 whole_117 whole_118 whole_119 whole_120 whole_121 whole_122 whole_123 whole_124 whole_125 whole_126 whole_127 whole_128 whole_129 whole_130 whole_131 whole_132 whole_133 whole_134 whole_135 whole_136 whole_137 whole_138 whole_139 whole_140 whole_141 whole_142 whole_143 whole_144 whole_145 whole_146 whole_147 whole_148 whole_149 whole_150 whole_151 whole_152 whole_153 whole_154 whole_155 whole_156 whole_157 whole_158 whole_159 whole_160 whole_161 whole_162 whole_163 whole_164 whole_165 whole_166 whole_167 whole_168 whole_169 whole_170 whole_171 whole_172 whole_173 whole_174 whole_175 whole_176 whole_177 whole_178 whole_179 whole_180 whole_181 whole_182 whole_183 whole_184 whole_185 whole_186 whole_187 whole_188 whole_189 whole_190 whole_191 whole_192 whole_193 whole_194 whole_195 whole_196 whole_197 whole_198 whole_199 whole_200 whole_201 whole_202 whole_203 whole_204 whole_205 whole_206 whole_207 whole_208 whole_209 whole_210 whole_211 whole_212 whole_213 whole_214 whole_215 whole_216 whole_217 whole_218 whole_219 whole_220 whole_221 whole_222 whole_223 whole_224 whole_225 whole_226 whole_227 whole_228 whole_229 whole_230 whole_231 whole_232 whole_233 whole_234 whole_235 whole_236 whole_237 whole_238 whole_239 whole_240 whole_241 whole_242 whole_243 whole_244 whole_245 whole_246 whole_247 whole_248 whole_249 whole_250 whole_251 whole_252 whole_253 whole_254 whole_255 whole_256 whole_257 whole_258 whole_259 whole_260 whole_261 whole_262 whole_263 whole_264 whole_265 whole_266 whole_267 whole_268 whole_269 whole_270 whole_271 whole_272 whole_273 whole_274 whole_275 whole_276 whole_277 whole_278 whole_279 whole_280 whole_281 whole_282 whole_283 whole_284 whole_285 whole_286 whole_287 whole_288 whole_289 whole_290 whole_291 whole_292 whole_293 whole_294 whole_295 whole_296 whole_297 whole_298 whole_299 whole_300 whole_301 whole_302 whole_303 whole_304 whole_305 whole_306 whole_307 whole_308 whole_309 whole_310 whole_311 whole_312 whole_313 whole_314 whole_315 whole_316 whole_317 whole_318 whole_319 whole_320 whole_321 whole_322 whole_323 whole_324 whole_325 whole_326 whole_327 whole_328 whole_329 whole_330 whole_331 whole_332 whole_333 whole_334 whole_335 whole_336 whole_337 whole_338 whole_339 whole_340 whole_341 whole_342 whole_343 whole_344 whole_345 whole_346 whole_347 whole_348 whole_349 whole_350 whole_351 whole_352 whole_353 whole_354 whole_355 whole_356 whole_357 whole_358 whole_359 whole_360 whole_361 whole_362 whole_363 whole_364 whole_365 whole_366 whole_367 whole_368 whole_369 whole_370 whole_371 whole_372 whole_373 whole_374 whole_375 whole_376 whole_377 whole_378 whole_379 whole_380 whole_381 whole_382 whole_383 whole_384 whole_385 whole_386 whole_387 whole_388 whole_389 whole_390 whole_391 whole_392 whole_393 whole_394 whole_395 whole_396 whole_397 whole_398 whole_399 whole_400 whole_401 whole_402 whole_403 whole_404 whole_405 whole_406 whole_407 whole_408 whole_409 whole_410 whole_411 whole_412 whole_413 whole_414 whole_415 whole_416 whole_417 whole_418 whole_419 whole_420 whole_421 whole_422 whole_423 whole_424 whole_425 whole_426 whole_427 whole_428 whole_429 whole_430 whole_431 whole_432 whole_433 whole_434 whole_435 whole_436 whole_437 whole_438 whole_439 whole_440 whole_441 whole_442 whole_443 whole_444 whole_445 whole_446 whole_447 whole_448 whole_449 whole_450 whole_451 whole_452 whole_453 whole_454 whole_455 whole_456 whole_457 whole_458 whole_459 whole_460 whole_461 whole_462 whole_463 whole_464 whole_465 whole_466 whole_467 whole_468 whole_469 whole_470 whole_471 whole_472 whole_473 whole_474 whole_475 whole_476 whole_477 whole_478 whole_479}

# Handoff: F2 transports, Session, relay (branch `f2-transport-relay`)

Author: F2 implementer (Claude Opus 5.5), 2026-12-10.

## What exists
- **`net::Session<T, S, F>`** (client side of the room protocol, any `Transport`): `Hello` on
  `Open`, `Welcome` (conn, token kept for storage, lobby), lobby mirror, blob assembly, automatic
  `BlobOk`/`BlobBad` for the current level via `MatchFactory::check_level`, `Start` →
  `MatchFactory::build` → `Lockstep`, every later `Log` entry routed to it, local seats updated on
  `LobbyState`. Ping every 2 s (RTT, room silence rule); nothing heard for 8 s → replace the
  connection; reconnect with token + `resume_seq` (`Lockstep::resync` first) with backoff, give up
  after 30 s. Fatal refusals (`VersionMismatch`, `RoomNotFound`, `RoomFull`, `InProgress`,
  `BadToken`, `TooLarge`) end in `SessionState::Failed`; others surface as `SessionEvent::Error`.
  `Draining`, `Desync`, `Ephemeral` surfaced; `badge()` gives UA `badge.lobby.transport`.
  Frame loop: `pump(now)`, drive `lockstep_mut()`, `flush()`, `drain_events()`.
- **`WsNative`**: non-blocking, poll-based tungstenite client, no runtime; `ws://` only.
  **`WsWeb`**: web-sys WebSocket (compiles for wasm32; not yet run in a browser).
- **`RoomHost::set_draining`** (F1 backlog 6) and `connections()`.
- **`relay`** (lib + bin): `POST /api/rooms`, `GET /ws?room=`, `GET /healthz`, static `dist/` (`.br`,
  immutable caching for trunk-hashed names), private `/internal/owns`. Rooms are `RoomHost`s on a
  LocalSet thread. Joins for rooms a sibling owns → `409` + `fly-replay: instance=<id>`; draining or
  full → `fly-replay: elsewhere=true`; replayed requests (`fly-replay-src`) are never bounced again.
  SIGTERM drains and exits once no match runs. `relay dev-proxy` emulates Fly's replay handling.
- **Lockstep:** `SeatLeft`/`Concede` call only `remove_seat` (Fable's ruling, c83a135); FakeSim
  ends the phase itself; entries after the end are consumed.

## Run it
- Tests: `nix develop .#headless --command cargo nextest run -p net -p relay -p proto`
- Two relays + proxy: `scripts/relay-local.sh` (or `--smoke`), proxy on `127.0.0.1:18080`.
- Single relay: `RELAY_ADDR=127.0.0.1:8080 RELAY_STATIC_DIR=dist cargo run -p relay`.
- Deploy files: `deploy/` (never run; `deploy.sh` refuses without `--i-have-the-gate`).

## Open
See `docs/status.md` → Backlog, items tagged F2.

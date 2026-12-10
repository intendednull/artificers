# Handoff: F1 netcode core (merged cc551d4, 2026-12-10)

Author: F1 implementer (Opus), transcribed by the PM from its final report.

## What exists
- **`proto::RoomCore`** (pure): `handle(now, from, msg, fresh)` / `handle_bytes`, `closed`,
  `tick(now)` → `Vec<Out{Send, Close}>`. `fresh` = 16 host-supplied random bytes (tokens, seeds).
  - Lobby: seats with one token per identity; hot-seat `AddLocalSeat`; bots owned by the admin;
    LLM-harness slot claimed by the next joining player; Kick by admin or seat owner; Start gated on
    ready + `LevelAck::Ok` for every seat; relay admin migration (bots move to the new admin); blobs
    checked by hash and forwarded in chunks; spectators may join mid-match.
  - Match: Input accepted only from the active seat's owner for the current turn (next-turn input held
    until quorum); per-turn tick cap; deadline per tech §4.3 with bot think time; Forfeit on expiry;
    SeatLeft after 10 s grace (silence and close alike); Concede; reconnect by token, replaying the
    log from `resume_seq`; rate limit.
  - Quorum: strict majority of identities (votes survive reconnect). Dissenters ejected (Desync +
    SeatLeft; spectators dropped). No-contest only when no majority is possible. `desyncs()` records all.
- **`proto::Lockstep<S: LockstepSim>`**: leader speculation; restore-and-replay on any non-echo entry;
  hashes released only once confirmed; `resync()` after resume reconnect (re-sends last two hashes);
  hash trail, `verify_trail`, rollback counter. Implemented for `sim::Sim` and
  `proto::testkit::FakeSim` (mini turn machine, seeded generators).
- **Codec:** `decode_client` / `decode_server` with 4 KB / 64 KB caps; `check_size`; `BLOB_TAG`.
  proto re-exports `sim::SeatId`.
- **`net`:** `Transport` trait, `TransportEvent`, `CloseReason`, `SendError`, `Loopback::pair`
  (Rc, wasm-safe), `RoomHost<T>` (`RoomHost::new(cfg, entropy)` serves a RoomCore over any transport).
- **Tests (27):** convergence over 60 random interleavings; non-owner/out-of-turn rejection; deadline
  forfeit; leader rollback; 1v1 desync → no-contest; minority dissenter ejected; reconnect (fresh tab
  and resume, 2–3 players); Concede; silent seat leaves; lobby rules; blobs; fuzz RoomCore
  (300 seeds × 400 msgs incl. mutated bytes) and Lockstep (200 seeds) never panic; hot-seat over Loopback.
  Mutation-checked (disabling rollback fails the leader test).

## Open (backlog)
1. Rollback replay is synchronous (up to a turn of ticks): may hitch a frame with the real sim.
2. `SetName` has no seat: hot-seat seats get "<name> N".
3. Nothing after Over/Desynced: no rematch / return to lobby.
4. **No client Session layer** (Hello, reconnect, routing Log → Lockstep) — tests have one; F2 owns it.
5. RoomHost reads 256 msgs/connection/pump; relay may want another policy.
6. `Draining` not emitted yet (relay/F2).
7. Blob caps 1 MiB/blob, 8 MiB/room: check with B2 once level sizes are known.

# Handoff: I2c, the external LLM seat over the relay (branch `i2c-sp-join`)

Author: I2c implementer (Claude Opus 5.5), 2026-12-11.

## Contract commits (cherry-picked to main by the PM)
- **e9defaf** (was 7d78b96): claim token for the `LLM Harness Slot` (Fable approved; tech §4.3/§4.4).
  `AddBot(LlmHarness)` mints the slot's seat token. Only the admin connection receives it, as
  `ServerMsg::ClaimToken {seat, token}` (tag 9, `PROTO_VERSION` 2); it is sent again when a
  connection becomes admin and after a `Kick` renumbers seats. A `Hello` with that token takes
  the slot through the reconnect-by-token path, so the same token reconnects mid-match. A
  tokenless `Hello` never takes the slot; a wrong token gets `BadToken`. Bug fixed on the way:
  `SetReady` now applies to a claimed slot (before, a claimed slot could never be ready).
  `SeatToken::to_hex`/`from_hex`; `net::Session::claim_tokens()` and `SessionEvent::ClaimToken`.
- **0a027d1**: `LobbyState.llm_think_s` (default 120) and `LobbyOp::SetLlmThink` (admin, lobby
  only, clamped to 15..=`RoomConfig.llm_think_max_s` = 600). `turn_deadline` uses it for LLM
  slots only; `Session::set_llm_think`. Wall-clock only: it is not in `MatchConfig`, `sim_id` or
  replays, and it stays under PROTO_VERSION 2.

## What exists (non-contract)
- **`artificers-cli join URL --room CODE --dir D [--token HEX] [--bot easy|tactical] [--name N]`**
  (`harness::join`, feature `online` = `net` + `net/wss`). This is a foreground process that holds
  the seat through `net::Session` over `WsNative`, plays it, and mirrors the room into a **joined
  match DIR**. The ordinary `artificers-cli match observe|preview|act|status|replay-check` commands work on
  that DIR:
  - mirror: `start.json`, `blobs/<hash>.bin`, `match.json` (`joined` block; other seats
    `remote`), and `log.jsonl` + `trail.jsonl` (canonical, written only when caught up);
  - `join.json`: the process's state and 1 s heartbeat (`state` = connecting/lobby/waiting/
    your_turn/running/over/ended/failed, `turn`, `done_turn`, step-report lines, `note`,
    `final_hash`, `reconnects`, `rtt_ms`);
  - `act` checks the plan exactly as locally, writes `plan.json`, waits until the process
    reports `done_turn ≥ turn`, then prints the usual result from the mirrored log (refactored
    `act_result`/`step_lines` are shared with local `act`). `observe`/`act` only see a
    decision when `join.json` says `your_turn` for the current turn. `status --wait SECS`
    blocks until it is your turn. A stale heartbeat (> 10 s) produces an error that says to
    restart `artificers-cli join`.
  - Bots plan on a thread so pings continue. Local input is paced at 120 ticks/s (30 input
    msgs/s, under the room's 60/s limit). After the outcome the process lingers 1.5 s so the
    final turn hashes reach quorum.
- **`artificers-cli host URL --dir D [--bot …] [--llm-slots N] [--players N] [--map M] [--hp N]
  [--llm-think S]`**: `POST /api/rooms` (plain http only), seat 1 as admin with a bot brain,
  adds slots, uploads the level, prints `ROOM`/`TOKEN` lines (also `D/room.json`), starts once
  everyone is seated, ready and acked, then plays like `artificers-cli join`.
- Why this design: one long-lived process owns the socket and the lockstep, and the turn files
  stay the interface, so LLM playtesters use the same commands as offline. It avoids a daemon
  protocol: the mirror *is* a match DIR, so observe/preview/replay-check need no new code path,
  and only `act` and the decision gate know about `join.json`.
- Docs: `docs/playtest/rules-primer.md` (live rooms paragraph) and `docs/playtest/llm-playtest.md`
  (operator steps).

## Tests and evidence
- proto netcode: `llm_harness_slot_is_claimed_by_token_only_and_reconnects`,
  `claim_tokens_follow_the_admin`, `llm_think_is_admin_only_lobby_only_and_clamped`,
  `llm_turn_deadline_uses_llm_think`; codec tag and hex round trip.
- `crates/harness/tests/join_e2e.rs` (feature `online`; spawns `target/debug/relay`; in `scripts/ci.sh`):
  1. bot vs bot (`artificers-cli host --bot tactical` vs `artificers-cli join --bot easy`) through **two relays and
     `relay dev-proxy`** (the relay-local.sh topology): the join is routed by fly-replay;
  2. **scripted LLM** (status --wait / observe / act with fallbacks) vs `artificers-cli host --bot easy` on
     one relay; after two accepted turns the `artificers-cli join` process is **SIGKILLed and restarted
     with the same token** (whole log replayed) and the match continues to the end (24 turns
     in the recorded run);
  3. a wrong claim token is refused (`BadToken`, exit 1, `join.json` failed).
  Each match checks: byte-identical `log.jsonl`/`trail.jsonl`/`start.json` in both DIRs, the
  same `final_hash` and outcome in both `join.json`s, and `replay-check` and `status` on both.
- **Relay e2e flake (P2a backlog), root cause:** `three_players_…_converge` asserted
  `relay.rooms() == (1, 0)` as soon as every *client* had its outcome. The relay only marks the
  room over after its room task has read a quorum of the final `TurnHash`es, which lags under
  load. Fix: keep pumping until the relay agrees (10 s cap). Reproduced before the fix, under 8
  busy loops with 4 parallel runs: **old 2/40 failures** at e2e.rs:306 `(1,1)`, **new 0/40**.
- **Local Docker relay:** Docker 29.6.1 rootless was available (no install). I built the static
  musl relay, used the **unchanged** `deploy/Dockerfile` with a temporary context (relay + a
  placeholder `dist/`, so no Bevy/trunk build), tagged `artificers-relay:i2c`, and ran it with
  `--memory 256m --cpus 1`. One `artificers-cli host --bot tactical` vs `artificers-cli join --bot easy` match ran
  through it; the relay logged `proto 2`; logs and trails were identical and replay-check was ok
  on both; 1.3 MiB, 0.05 % CPU. **No deploy files changed.** The gate request's evidence predates
  PROTO_VERSION 2 (its `artificers-relay:local` image is stale; `scripts/stage-deploy.sh --smoke`
  rebuilds it).

## Follow-ups
1. **I2a (lobby UI):** show `Session::claim_tokens()` beside each LLM slot (copy button), and
   the `llm_think_s` preset picker (Neon places it); `SessionEvent::ClaimToken` fires on change.
2. `artificers-cli host` cannot create rooms over https (no TLS HTTP client in harness without a new dep).
   On Fly, create the room in the browser; `artificers-cli join wss://…` is fine. A `wss`-capable `artificers-cli host`
   would need either a create-over-WebSocket message or an HTTP+TLS client (dep → PM).
3. Spellbooks: `artificers-cli join`/`artificers-cli host` use the lobby default book; add `--book` (`SetSpellbook`).
4. `artificers-cli join` with no `--token` and no `--bot` takes a human seat with no think allowance (it warns).
5. Fly spike: also run `artificers-cli join wss://<app>.fly.dev` once the gate opens (native TLS path).
6. In-process socket drops (not process restarts) are covered by the relay e2e `Cut` transport
   with FakeSim, not with the real sim through `artificers-cli join`.

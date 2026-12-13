# Live-2 + Lab-2 Handoff: Live Sequencer, Open-Session Rooms, Donor Snapshot Join & Dynamic Seats

Author: Gemini 4 Neon (implementer), 2026-12-13.
Branch: `live2-lab2` (branched off Fable-approved `live1-lab1` `2885ba3`).
`PROTO_VERSION`: `5 → 6` (Turn-Based `RoomCore`, `Lockstep`, and all existing tests remain 100% backward-compatible).
`SIM_VERSION`: unchanged (`16`; `crates/sim/**` untouched).

---

## 1. Implementation Summary

### 1.1 Live Sequencer (`Live-2`: `crates/proto`, `crates/net`, `crates/relay`)

- **Deterministic 60 Hz bundler (`BUNDLE_TICKS = 2`):**
  - `RoomCore` (`crates/proto/src/room_live.rs`) drives `MatchMode::Live` and Open-Session Sandbox rooms on a 60 Hz integer tick clock (`elapsed_ms * 60 >= (next_bundle_tick + 2) * 1000`), emitting `LogEntry::Bundle { first_tick, ctl, inputs }` at 30 Hz without ever simulating or waiting on slow clients.
  - `RoomCore::next_wake_ms(now)` lets the relay's `room_task` (`crates/relay/src/rooms.rs`) wake cleanly on the 33 ms bundle cadence for Live/Open-Session rooms while keeping Turn-Based/Lobby rooms on the 100 ms `TICK`.
  - Per-tick work cap: `MAX_BUNDLES_PER_TICK = 60` (2 s catch-up per pump) prevents OS stalls from hanging the room thread.
- **Per-seat input queues (`live-and-wego-spec.md` §2.1):**
  - Queue capped at `MAX_SEAT_QUEUE_TICKS = 30`. On overflow, the oldest tick with `act.is_none()` is dropped first so casts (`Act::Cast`, `Act::CastStroke`, `Act::Swift`, `Act::Sandbox`) are never silently lost.
  - Missing-input neutrality: an empty queue repeats the seat's last held `buttons` + `aim` with `act: None` for at most `REPEAT_HOLD_TICKS = 15` ticks, then reverts to `TickInput::default()`.
  - LLM harness seats (`BotKind::LlmHarness`) are refused in `MatchMode::Live` (`live-and-wego-spec.md` §2.4).
- **Bounded 10,800-tick input log ring (`LIVE_LOG_RING_TICKS = 10_800` = 3 min at 60 Hz):**
  - Stored as a bounded `VecDeque<LiveLogItem>` (`<= 5,400` bundles = `LIVE_LOG_RING_BUNDLES`). Old entries are evicted strictly so long-running open sessions stay O(1) in relay RAM.
  - Clients reconnecting with `resume_seq` inside the ring receive the exact missed tail entries directly; clients reconnecting older than the ring automatically transition to the Donor Snapshot Join path.
  - `Lockstep<S>` compacts consumed live bundle entries every 256 entries so long-running clients stay O(1) in memory as well.
- **Periodic state-hash cross-check (`LIVE_HASH_INTERVAL_TICKS = 120`):**
  - Every client emits `ClientMsg::LiveHash { tick, hash, ended }` every 120 ticks (and on `Needs::Finished(_)`).
  - Strict majority of active voters records the canonical hash in `canon_hashes` (last 8 checkpoints), ejects dissenters (`ServerMsg::Desync { turn: tick }` + `Ctl::SeatLeft`), aborts/fails over any active snapshot transfer from a dissenting donor, and ends Live Trial (`RoomPhase::Over`) when majority reports `ended == true`.
- **Live client driver (`crates/proto/src/lockstep.rs`):**
  - No speculation and no rollback (`live-and-wego-spec.md` §2.1).
  - `LiveBundleCursor` steps `LogEntry::Bundle` 1 tick per 60 Hz display frame; `recommended_live_step(target_buffer)` implements the adaptive 2–6 tick jitter buffer (up to 4 ticks/frame catch-up).
  - `LockstepSim` extended with defaulted Live/Open-Sandbox methods (`tick_multi`, `is_live`, `is_open_sandbox`, `enable_open_sandbox`, `add_seat`), implemented for `sim::Sim` and `FakeSim`.

### 1.2 Open-Session Rooms, Dynamic Seats & Donor Snapshot Join (`Lab-2`)

- **Open-Session lifecycle (`hub-spec.md` §5.1–§5.3):**
  - Started immediately with no ready check via `LobbyOp::StartOpenSession` or directly via `RoomCore::new_open_session(...)`, logging `LogEntry::OpenStart { epoch, start }`.
  - Dynamic `ClientMsg::EnterSeat { start, at }` and `ClientMsg::LeaveSeat(seat)` sequence `Ctl::SeatJoined { seat, start, at }` and `Ctl::SeatLeft(seat)` directly into `LogEntry::Bundle::ctl`, applied in exact order immediately before `first_tick` on every connected client.
  - Vacated seat slots `0..MAX_SEATS (6)` are reused immediately; `LeaveSeat` + `EnterSeat` back-to-back performs an atomic spellbook/skin swap on the same slot without a dedicated swap primitive (`hub-spec.md` §5.3).
  - Disconnecting in an Open Session frees the seat immediately (no 120 s away grace).
  - **30 s hidden-tab seat leave:** `ClientMsg::TabHidden(true)` skips the connection as a snapshot donor and automatically leaves its seat after `HIDDEN_TAB_LEAVE_MS = 30_000` while keeping the WebSocket open as a spectator.
  - **Empty open-session auto-close:** once an Open Session has 0 connections for `OPEN_SESSION_EMPTY_TTL_MS = 5_000` ms (vs 150 s for Turn-Based/Lobby rooms), `relay/src/rooms.rs` retires it promptly so Fly Machines scale to zero cleanly.
- **Donor Snapshot Join (`hub-spec.md` §5.2, §5.5):**
  - Late joiners under `FAST_FORWARD_LOG_TICKS = 1_800` (with epoch start still in the ring) fast-forward the canonical log directly.
  - Late joiners past `1_800` ticks (or reconnectors past the 10,800-tick ring) receive `ServerMsg::SnapshotPending` and enter the donor snapshot pipeline:
    1. Sequencer picks the next 120-tick hash checkpoint `T` and sends `ServerMsg::SnapshotWanted { transfer_id, tick: T }` to the highest-priority eligible visible donor (admin first, then seated peers, then caught-up spectators).
    2. Donor's `Lockstep` clones `sim` at exact `sim.tick_count() == T` (after bundle `[T-2, T)` finishes and before bundle `[T, T+2)` starts — zero ordering ambiguity with `Ctl::SeatJoined`/`SeatLeft`).
    3. Donor compresses `sim.snapshot()` off the hot path via `MatchFactory::encode_snapshot` (delegated to `content`'s `miniz_oxide` codec — keeping `proto`, `net`, and `relay` free of `content`/`miniz_oxide` per `scripts/check-deps.sh`), computes 128-bit `BlobHash` (`xxh3_128`), and streams `ClientMsg::SnapshotBegin` + bounded `<= 60 KiB` `ClientMsg::SnapshotChunk`s (`<= 64 KiB` wire frame).
    4. Relay validates donor identity, `transfer_id`, `tick`, `1 <= total_len <= 1 MiB`, sequential `offset`, and `<= 60 KiB` chunk size, and forwards chunks directly to coalesced recipients **without buffering snapshot bytes in relay memory**.
    5. On the final chunk, relay immediately streams tail log entries from `tail_from_seq` (`first_tick == T`) onward so the joiner replays `T..=current_tick` bit-for-bit.
    6. Joiner verifies sequential offsets, exact `total_len`, 128-bit `BlobHash`, bounded inflate (`<= MAX_SNAPSHOT_RAW_BYTES`, zip-bomb protected), Fable-approved `Sim::restore`, exact `sim.tick_count() == T`, and canonical `state_hash` (when known). Any failure discards the buffer and sends `ClientMsg::SnapshotReject { transfer_id }`.
    7. Failover & epoch fallback: donor disconnect, begin timeout (`3 s` after `T` is emitted), finish timeout (`15 s` after `SnapshotBegin`), relay-detected size/offset violation, or joiner `SnapshotReject` immediately blacklists that donor for the transfer and fails over to the next honest donor. If no eligible donor remains, the open session performs an automatic **Epoch Restart** (`LogEntry::OpenStart { epoch + 1 }`).
  - Note for `Hub-2`: `crates/content/src/pixel.rs` currently exports `encode_deflate` (raw deflate level 9) and `decode_inflate` (bounded `miniz_oxide`); when `Hub-2` touches `crates/content`, exposing a 5-line `zlib` level 1 pair (`miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1)` / `decompress_to_vec_zlib_with_limit(&z, MAX_SNAPSHOT_RAW_BYTES)`) plugs straight into `MatchFactory::{encode_snapshot, restore_snapshot}` for ~12× faster donor compression (`live1-lab1.md` §2.2).

---

## 2. Security & DoS Hardening Table (For Fable's Security Review)

| Surface / Threat | Enforced Bound / Mechanism | Where Enforced |
| :--- | :--- | :--- |
| Wire frame size (regular frames) | Strict `<= MAX_MSG` (`4 KiB`) pre-decode; directional tag checks (`CLIENT_SNAPSHOT_CHUNK_TAG = 13`, `SERVER_SNAPSHOT_CHUNK_TAG = 12`) prevent 64 KiB `SnapshotBegin` / `SnapshotAbort` | `crates/proto/src/lib.rs` (`check_client_size`, `check_server_size`) |
| Wire frame size (snapshot chunks) | `<= MAX_BLOB_MSG` (`64 KiB`) pre-decode; `1 <= chunk.bytes.len() <= SNAPSHOT_CHUNK_BYTES` (`60 KiB`) | `crates/proto/src/lib.rs`, `room_live.rs`, `session.rs` |
| Compressed snapshot total size | `1 <= total_len <= MAX_SNAPSHOT_COMPRESSED_BYTES` (`1 MiB` = `1_048_576` B) enforced before any chunk is forwarded or buffered | `room_live.rs` (`snapshot_begin`), `session.rs` |
| Zip-bomb / inflate OOM | Joiner does NOT preallocate untrusted `total_len`; checks 128-bit `BlobHash` before inflating; bounded inflate capped strictly at `MAX_SNAPSHOT_RAW_BYTES` (`1024*576*4 + 256 KiB` = `2,621,440` B, matching `Sim::restore`'s `MAX_SNAPSHOT_BYTES`) via `miniz_oxide::inflate::decompress_to_vec_with_limit` | `session.rs`, `MatchFactory::restore_snapshot` (`content::pixel::decode_inflate`) |
| Untrusted snapshot state corruption | Full Fable-approved `Sim::restore` structural/bounds/INV-4/5/8 validation + exact `sim.tick_count() == tick` + canonical `state_hash()` verification | `crates/sim` (`Sim::restore`), `session.rs` (`on_snapshot_chunk`) |
| Relay RAM exhaustion from snapshots | Zero snapshot buffering in relay (forwards chunks directly in O(1) RAM, tracking only `offset`/`total_len`); bounded `10,800`-tick ring (`<= 5,400` bundles) | `room_live.rs` (`snapshot_chunk`, `append_live`) |
| Donor-request amplification DoS | `MAX_CONCURRENT_SNAPSHOTS = 1` per room; joiners within `SNAPSHOT_COALESCE_MS = 5 s` share one transfer; `SNAPSHOT_REQ_COOLDOWN_MS = 2 s` between distinct non-failover transfers; `MAX_SPECTATORS = 8` + per-conn token bucket (`60/s`, burst `120`) | `room_live.rs` (`enqueue_snapshot_joiner`, `start_snapshot_transfer`) |
| Forged `SnapshotReject` DoS | Accepted ONLY from a `ConnId` that was an actual recipient of `transfer_id` (removed once rejected); per-connection cap `MAX_SNAPSHOT_REJECTS_PER_CONN = 3` closes abusive joiner | `room_live.rs` (`snapshot_reject`) |
| Rogue / unsolicited donor chunks | Only assigned `active_snapshot.donor` with matching `transfer_id`, `tick`, sequential `offset`, and `offset + len <= total_len` accepted; donor violations abort & immediately fail over; non-donors refused with `Malformed` | `room_live.rs` (`snapshot_begin`, `snapshot_chunk`) |
| Stalled / hidden-tab donor DoS | Hidden tabs (`TabHidden(true)`) skipped as donors; `DONOR_BEGIN_TIMEOUT_MS = 3 s` (measured after `target_tick` emitted) and `DONOR_FINISH_TIMEOUT_MS = 15 s` fail over automatically; all-donors-failed triggers Epoch Restart | `room_live.rs` (`pick_donor`, `tick_snapshot_transfers`, `failover_active_snapshot`) |
| Epoch restart spam | `ClientMsg::ResetEpoch` rate-limited to 1 per `EPOCH_RESTART_COOLDOWN_MS = 10 s` (player connections only, not syncing spectators) | `room_live.rs` (`reset_epoch`) |
| Open-session seat hoarding & oversized `EnterSeat` | Max 1 active seat per connection in Open Session; `spellbook.name <= 64` B (no control chars), `<= SPELL_MAX_MODULES` per spell, `team < MAX_SEATS`, `artificers = 1`, `<= 12` `Ctl` per bundle | `room_live.rs` (`enter_seat`, `valid_enter_start`) |
| Live input / hash bucket flooding | `LiveInput` rejects empty/zero-run/`> 30` ticks; queue capped at 30 ticks; `LiveHash` only accepted for valid 120-tick checkpoints within window; `hash_buckets` & `canon_hashes` capped at 8 entries | `room_live.rs` (`live_input`, `live_hash`) |
| Fly Machine scale-to-zero | `HIDDEN_TAB_LEAVE_MS = 30 s` frees idle seated tabs; empty open sessions auto-close after `OPEN_SESSION_EMPTY_TTL_MS = 5 s` | `room_live.rs`, `crates/relay/src/rooms.rs` |

---

## 3. Verification Evidence

Executed on a Fly Sprite (`--backend sprite --needs nix`, torn down immediately after completion and verified `hosts_up: 0`):

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `nix develop .#headless`).
- **Command:**
  ```bash
  nix develop .#headless --command bash -c 'set -euo pipefail; rustc --version; cargo fmt --all --check; scripts/check-deps.sh; cargo clippy --locked -p proto -p net -p relay -p harness --all-targets -- -D warnings; cargo nextest run --locked -p proto -p net -p relay -p harness; cargo test --locked -p net --features wss'
  ```
- **Results (exit code `0`):**
  - `cargo fmt --all --check`: **PASS** (0 formatting diffs).
  - `scripts/check-deps.sh`: **PASS** (`check-deps: ok (10 crates)`).
  - `cargo clippy --locked -p proto -p net -p relay -p harness --all-targets -- -D warnings`: **PASS** (0 warnings across `proto`, `net`, `relay`, `harness`, `agent`, `ui`).
  - `cargo nextest run --locked -p proto -p net -p relay -p harness`: **PASS** (`151 tests run: 151 passed (1 slow), 2 skipped` in `61.794s`).
  - `cargo test --locked -p net --features wss`: **PASS** (`23 passed, 1 ignored` unit + `1 passed` `hot_seat` + `13 passed` `session` + `0` doc-tests = `37 passed, 0 failed, 1 ignored`).

### Key Live-2 + Lab-2 Test Coverage Added

1. **`crates/proto/tests/live2_lab2.rs`** (6 unit & adversarial security tests):
   - `live_sequencer_bundles_at_30hz_holds_15_ticks_and_drops_non_action_first`
   - `bounded_10800_tick_log_ring_evicts_old_entries_and_triggers_snapshot_on_old_reconnect`
   - `live_hash_quorum_ejects_dissenter_and_refuses_llm_seat_in_live_trial`
   - `open_session_dynamic_seats_slot_reuse_book_swap_and_hidden_tab_leave`
   - `donor_coalescing_timeouts_adversarial_bounds_epoch_fallback_and_handoff`
   - `lockstep_from_snapshot_and_chunk_size_constants_stay_within_wire_caps`
2. **`crates/relay/tests/live2_lab2_e2e.rs`** (6 real-socket WebSocket E2E tests against real `Relay`):
   - `open_session_three_players_mutate_and_seat4_snapshot_join_converges` (`4.067s`)
   - `open_session_seat2_leaves_and_rejoins_with_different_spellbook_bit_identical` (`4.069s`)
   - `corrupt_zip_bomb_and_oversized_donor_rejected_and_fails_over_to_honest_donor` (`12.099s`)
   - `oversized_donor_snapshot_header_rejected_at_relay_and_fails_over` (`6.066s`)
   - `donor_timeout_failover_works_cleanly_over_real_sockets` (`6.070s`)
   - `hidden_tab_seat_leave_and_empty_open_session_auto_close` (`0.876s`)
3. **`crates/harness/tests/live2_lab2_real_sim_e2e.rs`** (2 real `sim::Sim` + real `content::Tables` + real `miniz_oxide` E2E tests):
   - `real_sim_open_session_donor_snapshot_zip_bomb_failover_and_book_swap_converge_bit_for_bit` (`0.321s`): proves 3 players mutating real falling-sand terrain + spawning real dummies, an 8 MiB real-deflate zip-bomb from a malicious donor rejected via `content::pixel::decode_inflate` (`MAX_SNAPSHOT_RAW_BYTES` cap) and failing over to an honest donor, real `Sim::snapshot()` -> `encode_deflate` -> `decode_inflate` -> `Sim::restore()` + tail replay converging to identical `Sim::state_hash()` across all 4 seats, and Seat 2 leaving + rejoining with a different spellbook staying bit-identical.
   - `real_sim_live_trial_two_players_converge_with_periodic_live_hashes` (`0.016s`): proves 2-player Live Trial (`BUNDLE_TICKS = 2`) with real `Sim` converging at periodic 120-tick `LiveHash` checkpoints.

# `Party-1` Relay Security Hardening (`R2`, `R3`, `M1`, `L1`, Slowloris & IP Extraction)

**Branch:** `party1-hardening` (rebased/merged with `main` `0d1d065`)  
**Scope:** Fable's `Party-1` re-review backlog (`R2` per-address concurrent caps + IPv6 `/56` ceiling, `R3` precedence-aware two-Machine revival tie-break), Fable's `Party-1-Hardening` follow-up (IPv4 `/32` `16/96` concurrent caps, `M1` revive gate before sibling `find_other`, `L1` IPv6 `/56` auth-failure isolation, and permanent `fx_a`–`fx_d` regression tests), un-welcomed slowloris retirement bounds, pre-hello Ping flood protection, and `Fly-Client-IP` / IPv4-mapped IPv6 canonicalization.  
**File ownership:** Strictly `crates/relay/src/parties.rs`, minimal Party-only hooks in `crates/relay/src/lib.rs`, `crates/relay/tests/party_hardening.rs`, and this doc (`PROTO_VERSION` and `PARTY_PROTO_VERSION` unchanged).

---

## 1. Hardening Summary

| Finding / Surface | Fix | Files |
| :--- | :--- | :--- |
| **`R2`: Per-address concurrent live-party & WebSocket caps + IPv6 `/56` ceiling (IPv4 `16/96`)** | Added `IpConcurrentCap` + RAII `SlotGuard` and `PartyConcurrentLimits` with separate IPv4 `/32` and IPv6 `/64`+`/56` tiers (defaults: **`16`** concurrent parties / **`96`** concurrent sockets per IPv4 `/32` for NATed offices/campuses; **`8`** / **`32`** per IPv6 `/64`; **`16`** / **`64`** per IPv6 `/56`). Enforced atomically on `POST /api/parties`, `POST /api/parties/revive`, and `GET /ws/party` (pre-upgrade socket guard + WS cold-revival party guard). Guards drop automatically on party retirement, drain handoff, duplicate eviction, sibling replay/refusal, or WS close (zero leak, zero-count entries pruned immediately; table bounded at `MAX_RATE_IPS = 4096` and fails closed when saturated). Fixed-window rate limiters (`creates`, `connects`, `auth_failures`) also enforce an aggregate IPv6 `/56` ceiling (`2x` per-`/64` limit) atomically so a residential `/56` cannot multiply limits by 256×. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |
| **`M1`: Revive rate-limit & concurrent-cap gate BEFORE sibling `find_other`** | Moved `allow_create(ip)` and `acquire_party_slot(ip)` BEFORE `party_owners.find_other` on both `POST /api/parties/revive` and the WS `FirstWsFrame::Revive` cold-revival path (and moved `acquire_socket_slot(ip)` before the pre-upgrade `find_other` on `GET /ws/party`). Self-generated valid `(code, secret)` revive floods (with or without a spoofed `fly-replay-src` header) now return `429` / `PartyErrorCode::RateLimited` immediately with **zero** `/internal/owns` sibling probes once gated; RAII `SlotGuard` drops cleanly if `find_other` returns a sibling replay/conflict or the Machine is draining. | `crates/relay/src/lib.rs` |
| **`L1`: IPv6 `/56` auth-failure isolation** | Fixed `IpWindowLimiter::record_failure` / `table_record_failure` so an IPv6 `/64` only increments its aggregate `/56` auth-failure bucket while that `/64` is still below `auth_failures_per_window` (matching `check_and_record` for `creates` and `connects`). A single already-blocked `/64` flooding auth failures can no longer push unrelated `/64`s in the same `/56` over the `2x` `/56` ceiling, while two distinct `/64`s exhausting their budgets still trip the `/56` ceiling cleanly. | `crates/relay/src/parties.rs` |
| **`R3`: Existing party & retired alias beat lower-ID Machine revival** | Added `OwnerState` precedence (`RetiredAlias < Existing < EstablishedRevival < FreshRevival`) emitted via `x-party-owner-state` header on private `GET /internal/owns?party=<code>` (plain `<machine_id>` body kept intact for rolling-deploy compatibility; missing header defaults safely to `Existing`). `PartyOwner::beats` compares `(state, machine_id)` ascending and ignores self. `PartyOwners::find_other` never caches `FreshRevival`. Immediate tie-break (`revive_party`, `ws_party`) and periodic post-revival tie-break (`party_task`) now yield whenever a sibling holds a higher-precedence state (`RetiredAlias`, `Existing`, `EstablishedRevival`) or an equal state with a lower `machine_id`. If a sibling reports `RetiredAlias`, HTTP revival directly returns `403 Forbidden` (and WS revival `PartyNotFound`) with auth failure recorded. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |
| **Cross-instance map clobbering & adopt collision safety** | Assigned every spawned party task a unique monotonic `instance_id: u64`. `remove_all`, `retire`, `rotate_code`, and `evict_duplicate` verify `entry.handle.instance_id == instance_id`, and `evict_duplicate` only evicts `!is_alias && revived` entries. `Parties::adopt` detects if a retired alias collides with a stale local `revived` duplicate, evicts the duplicate cleanly, and installs the adopted party's `RetiredAlias` without allowing the exiting stale task to delete the adopted entry. | `crates/relay/src/parties.rs` |
| **Un-welcomed slowloris keep-alive bypass & pre-hello Ping flood** | Fixed a keep-alive bypass in `party_task` where chaining silent un-welcomed WebSockets kept `host.connections() > 0` and prevented `UNJOINED_PARTY_TTL_MS` (30 s) / `PARTY_IDLE_TTL_MS` (150 s) retirement indefinitely. Added a hard retirement bound (`ttl + hello_timeout`) when `welcomed_connections() == 0` that closes all lingering un-welcomed sockets and retires the party unconditionally; last-moment `joins` arrivals in `retire` no longer reset `empty_since`. Capped pre-hello Ping/Pong control frames at `MAX_PRE_HELLO_CONTROL_FRAMES = 32` in both `PartySocketEnds::run_with_hook` and `read_first_data_frame` so Ping floods close immediately instead of spinning CPU until `hello_timeout`. | `crates/relay/src/parties.rs` |
| **`Fly-Client-IP` & IPv4-mapped IPv6 canonicalization + `Cache-Control: no-store`** | Added `canonical_ip` and `extract_client_ip`: canonicalizes IPv4-mapped IPv6 (`::ffff:a.b.c.d`) to plain IPv4 `/32` (preventing dual-stack sockets from collapsing all IPv4 peers into one `::/64` IPv6 bucket), ignores `X-Forwarded-For` unconditionally, reads the **rightmost** `Fly-Client-IP` header only when `FLY_APP_NAME` is set (`trust_fly_client_ip == true`), and falls back safely to canonical `peer.ip()` on malformed headers. Added `Cache-Control: no-store` to `POST /api/parties/revive` responses. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |

---

## 2. Scope Boundaries & Deferred Items (Zero Collision)

- **Room half of `R2` (`crates/relay/src/rooms.rs`, `create_room`, room path in `ws`):** Intentionally untouched on this branch. `IpConcurrentCap` and `SlotGuard` in `crates/relay/src/parties.rs` are factored as clean public primitives ready to plug directly into room creation and room WebSockets in a dedicated follow-up.
- **Private `/internal/*` shared-secret auth (`docs/status.md` backlog):** Requires a Fly secret provisioned via the Concierge and spans both `siblings.rs` (rooms) and `parties.rs`; remains in the Concierge-gated relay hardening backlog.

---

## 3. Permanent Regression Tests

- **Unit tests (`crates/relay/src/parties.rs` — 7 tests):**
  - `parse_revive_json_accepts_valid_13char_and_rejects_junk`
  - `ip_rate_limiter_buckets_ipv6_by_64_and_never_clears_active_blocks_on_overflow` (including IPv6 `/56` aggregate rate ceiling)
  - `ip_rate_limiter_evicts_oldest_non_blocked_entry_before_failing_closed`
  - `ipv4_mapped_ipv6_canonicalizes_and_extract_client_ip_hardens_headers`
  - `concurrent_cap_enforces_ipv4_ipv6_64_and_56_and_releases_on_drop` (explicitly asserts default `16/96` IPv4 `/32` + IPv4-mapped IPv6, `8/32` IPv6 `/64`, and `16/64` IPv6 `/56` caps)
  - `l1_single_ipv6_64_auth_failures_cannot_block_neighbour_64_in_same_56`
  - `owner_state_precedence_ranks_retired_and_existing_above_lower_id_revival`
- **Adversarial E2E suite (`crates/relay/tests/party_hardening.rs` — 9 tests):**
  1. `r2_concurrent_party_cap_enforced_across_http_revive_ws_and_ipv6_56_with_raii_cleanup`
  2. `r2_concurrent_socket_cap_enforced_and_released_on_disconnect_and_ipv6_56`
  3. `r3_existing_party_and_retired_alias_beat_lower_machine_id_revival` (4-part two-relay test: `RetiredAlias` vs lower-ID `FreshRevival` + `DevProxy` kicked refusal; `Existing` vs lower-ID `FreshRevival`; simultaneous `FreshRevival` lower-ID convergence; drain `adopt` evicting colliding stale revival without clobbering retired alias)
  4. `slowloris_chained_unwelcomed_sockets_cannot_prevent_retirement_and_ping_flood_closes_fast`
  5. `client_ip_extraction_ignores_xff_takes_rightmost_fly_ip_and_canonicalizes_v4_mapped_v6`
  6. `m1_rate_limited_revive_does_not_amplify_sibling_probes` (proves zero sibling `/internal/owns` amplification across HTTP create-rate cap, spoofed `fly-replay-src`, HTTP concurrent party cap, WS cold-revive cap, and pre-upgrade WS socket cap)
  7. `r3_spoofed_replay_header_cannot_duplicate_existing_party` (proves spoofed `fly-replay-src` on HTTP revive and WS cold-revive cannot duplicate an `Existing` party onto a lower-ID Machine)
  8. `slowloris_joined_then_empty_party_retires_under_chained_silent_sockets` (proves a joined-then-empty party allows real-member reconnect before `idle_ttl` and retires within `idle_ttl + hello_timeout` under chained silent sockets with full RAII slot cleanup)
  9. `l1_single_ipv6_64_auth_failures_do_not_block_neighbour_64_in_same_56` (limiter + live HTTP `Fly-Client-IP` E2E proving one `/64` hitting auth-block never blocks unrelated `/64`s in the same `/56`, while two `/64`s exhausting their budgets still enforce the `/56` aggregate ceiling)

---

## 4. Verification Evidence (Follow-up after `main` `0d1d065` merge)

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` via flake `nix develop .#headless`.
- **Command 1 (full headless CI gate):**
  `CI_HEADLESS=1 CI_JOBS=3 ARTIFICERS_NO_AUDIO=1 nice -n 10 nix develop .#headless -c scripts/ci.sh` (with isolated `CARGO_TARGET_DIR`)
  - `cargo fmt --all --check`: PASS.
  - `scripts/check-deps.sh`: `check-deps: ok (10 crates)`.
  - `scripts/license-audit.sh`: `license-audit: ALL CHECKS PASSED` (0 local paths, 0 private IPs, 0 drift).
  - Clippy `-D warnings` (all headless crates + `--all-features` + `net` on `wasm32`): PASS (0 warnings).
  - Headless `cargo nextest` (`sim`, `content`, `proto`, `net`, `agent`, `ui`, `harness`, `relay`, `audio`): **617 passed, 0 failed, 6 skipped** (229.666 s).
  - Headless doctests: **2 passed, 0 failed**.
  - `net --features wss`: **40 passed, 0 failed, 1 skipped** (0.070 s).
  - `harness::join_e2e`: **3 passed, 0 failed** (39.611 s).
  - `INV-2` native vs `wasm32-wasip1` (wasmtime): seeds 1, 7, 42 + 3 golden replays bit-identical.
  - **Result:** `=== ci: all green`.
- **Command 2 (relay crate targeted suite):**
  `ARTIFICERS_NO_AUDIO=1 nice -n 10 nix develop .#headless -c cargo nextest run --locked -p relay`
  - **56 passed, 0 failed, 3 skipped** (14.733 s), including all 7 `relay::parties::tests` unit tests, all 9 `relay::party_e2e` E2E tests, all 9 `relay::party_hardening` adversarial E2E tests, and all `relay::live2_lab2_e2e` / `relay::e2e` tests.

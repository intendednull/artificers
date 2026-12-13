# `Party-1` Relay Security Hardening (`R2`, `R3`, Slowloris & IP Extraction)

**Branch:** `party1-hardening` (branched from `main` `d197f4e`)  
**Scope:** Fable's `Party-1` re-review backlog (`R2` per-address concurrent caps + IPv6 `/56` ceiling, `R3` precedence-aware two-Machine revival tie-break), un-welcomed slowloris retirement bounds, pre-hello Ping flood protection, `Fly-Client-IP` / IPv4-mapped IPv6 canonicalization, and permanent adversarial regression tests.  
**File ownership:** Strictly `crates/relay/src/parties.rs`, minimal Party-only hooks in `crates/relay/src/lib.rs`, `crates/relay/tests/party_hardening.rs`, and this doc (zero overlap with `Live-2 + Lab-2` or `Party-2`; `PROTO_VERSION` and `PARTY_PROTO_VERSION` unchanged).

---

## 1. Hardening Summary

| Finding / Surface | Fix | Files |
| :--- | :--- | :--- |
| **`R2`: Per-address concurrent live-party & WebSocket caps + IPv6 `/56` ceiling** | Added `IpConcurrentCap` + RAII `SlotGuard` and `PartyConcurrentLimits` (defaults: `8` concurrent parties per IPv4 `/32` or IPv6 `/64`, `16` per IPv6 `/56`; `32` concurrent sockets per `/32` or `/64`, `64` per `/56`). Enforced atomically on `POST /api/parties`, `POST /api/parties/revive`, and `GET /ws/party` (pre-upgrade socket guard + WS cold-revival party guard). Guards drop automatically on party retirement, drain handoff, duplicate eviction, or WS close (zero leak, zero-count entries pruned immediately; table bounded at `MAX_RATE_IPS = 4096` and fails closed when saturated). Fixed-window rate limiters (`creates`, `connects`, `auth_failures`) also enforce an aggregate IPv6 `/56` ceiling (`2x` per-`/64` limit) atomically so a residential `/56` cannot multiply limits by 256×. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |
| **`R3`: Existing party & retired alias beat lower-ID Machine revival** | Added `OwnerState` precedence (`RetiredAlias < Existing < EstablishedRevival < FreshRevival`) emitted via `x-party-owner-state` header on private `GET /internal/owns?party=<code>` (plain `<machine_id>` body kept intact for rolling-deploy compatibility; missing header defaults safely to `Existing`). `PartyOwner::beats` compares `(state, machine_id)` ascending and ignores self. `PartyOwners::find_other` never caches `FreshRevival`. Immediate tie-break (`revive_party`, `ws_party`) and periodic post-revival tie-break (`party_task`) now yield whenever a sibling holds a higher-precedence state (`RetiredAlias`, `Existing`, `EstablishedRevival`) or an equal state with a lower `machine_id`. If a sibling reports `RetiredAlias`, HTTP revival directly returns `403 Forbidden` (and WS revival `PartyNotFound`) with auth failure recorded. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |
| **Cross-instance map clobbering & adopt collision safety** | Assigned every spawned party task a unique monotonic `instance_id: u64`. `remove_all`, `retire`, `rotate_code`, and `evict_duplicate` verify `entry.handle.instance_id == instance_id`, and `evict_duplicate` only evicts `!is_alias && revived` entries. `Parties::adopt` detects if a retired alias collides with a stale local `revived` duplicate, evicts the duplicate cleanly, and installs the adopted party's `RetiredAlias` without allowing the exiting stale task to delete the adopted entry. | `crates/relay/src/parties.rs` |
| **Un-welcomed slowloris keep-alive bypass & pre-hello Ping flood** | Fixed a keep-alive bypass in `party_task` where chaining silent un-welcomed WebSockets kept `host.connections() > 0` and prevented `UNJOINED_PARTY_TTL_MS` (30 s) / `PARTY_IDLE_TTL_MS` (150 s) retirement indefinitely. Added a hard retirement bound (`ttl + hello_timeout`) when `welcomed_connections() == 0` that closes all lingering un-welcomed sockets and retires the party unconditionally; last-moment `joins` arrivals in `retire` no longer reset `empty_since`. Capped pre-hello Ping/Pong control frames at `MAX_PRE_HELLO_CONTROL_FRAMES = 32` in both `PartySocketEnds::run_with_hook` and `read_first_data_frame` so Ping floods close immediately instead of spinning CPU until `hello_timeout`. | `crates/relay/src/parties.rs` |
| **`Fly-Client-IP` & IPv4-mapped IPv6 canonicalization + `Cache-Control: no-store`** | Added `canonical_ip` and `extract_client_ip`: canonicalizes IPv4-mapped IPv6 (`::ffff:a.b.c.d`) to plain IPv4 `/32` (preventing dual-stack sockets from collapsing all IPv4 peers into one `::/64` IPv6 bucket), ignores `X-Forwarded-For` unconditionally, reads the **rightmost** `Fly-Client-IP` header only when `FLY_APP_NAME` is set (`trust_fly_client_ip == true`), and falls back safely to canonical `peer.ip()` on malformed headers. Added `Cache-Control: no-store` to `POST /api/parties/revive` responses. | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs` |

---

## 2. Scope Boundaries & Deferred Items (Zero Collision)

- **Room half of `R2` (`crates/relay/src/rooms.rs`, `create_room`, room path in `ws`):** Intentionally untouched to maintain zero merge overlap with `Live-2 + Lab-2`. `IpConcurrentCap` and `SlotGuard` in `crates/relay/src/parties.rs` are factored as clean public primitives ready to plug directly into room creation and room WebSockets once `Live-2 + Lab-2` merges.
- **Private `/internal/*` shared-secret auth (`docs/status.md` backlog):** Requires a Fly secret provisioned via the Concierge and spans both `siblings.rs` (rooms) and `parties.rs`; remains in the Concierge-gated relay hardening backlog.

---

## 3. Permanent Regression Tests

- **Unit tests (`crates/relay/src/parties.rs`):**
  - `ip_rate_limiter_buckets_ipv6_by_64_and_never_clears_active_blocks_on_overflow` (extended with IPv6 `/56` aggregate rate ceiling)
  - `ipv4_mapped_ipv6_canonicalizes_and_extract_client_ip_hardens_headers`
  - `concurrent_cap_enforces_ipv4_ipv6_64_and_56_and_releases_on_drop`
  - `owner_state_precedence_ranks_retired_and_existing_above_lower_id_revival`
- **Adversarial E2E suite (`crates/relay/tests/party_hardening.rs`):**
  1. `r2_concurrent_party_cap_enforced_across_http_revive_ws_and_ipv6_56_with_raii_cleanup`
  2. `r2_concurrent_socket_cap_enforced_and_released_on_disconnect_and_ipv6_56`
  3. `r3_existing_party_and_retired_alias_beat_lower_machine_id_revival` (4-part two-relay test: `RetiredAlias` vs lower-ID `FreshRevival` + `DevProxy` kicked refusal; `Existing` vs lower-ID `FreshRevival`; simultaneous `FreshRevival` lower-ID convergence; drain `adopt` evicting colliding stale revival without clobbering retired alias)
  4. `slowloris_chained_unwelcomed_sockets_cannot_prevent_retirement_and_ping_flood_closes_fast`
  5. `client_ip_extraction_ignores_xff_takes_rightmost_fly_ip_and_canonicalizes_v4_mapped_v6`

---

## 4. Verification Evidence (Fly Sprite)

- **Host:** Ephemeral Fly Sprite (`--backend sprite --job party1-hard-gate --needs nix --ttl 60m`), `CI_JOBS=4 RUNEBREAK_NO_AUDIO=1` (with an isolated Sprite `CARGO_TARGET_DIR`), torn down via `compute down` and verified absent (`0` matches in `compute ls`).
- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` via flake `nix develop .#headless`.
- **`cargo fmt --all --check`:** PASS.
- **`scripts/check-deps.sh`:** PASS.
- **Headless Clippy (`-D warnings`):**
  - `cargo clippy --locked -p sim -p content -p proto -p net -p agent -p ui -p harness -p relay -p audio --all-targets -- -D warnings` → PASS (0 warnings).
  - `cargo clippy --locked -p harness -p net --all-features --all-targets -- -D warnings` → PASS (0 warnings).
- **`cargo nextest run --locked -p proto -p net -p relay -p harness`:** **173 passed, 0 failed, 2 skipped** (50.96 s), including all 6 `relay::parties::tests` unit tests, all 9 `relay::party_e2e` E2E tests, and all 5 new `relay::party_hardening` adversarial E2E tests.
- **`cargo test --locked -p net --features wss`:** **40 passed, 0 failed, 1 ignored** (26 unit + 1 `hot_seat` + 13 `session`; 1 pre-existing `wss_public` network test ignored).
- **Result:** `=== GATE ALL GREEN`.

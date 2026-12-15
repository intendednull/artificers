# `Party-1` Handoff & Critical Security Review Brief

**Branch:** `party1` (branched from `main` `c8182b2`)  
**Spec:** [`docs/handoff/hub-spec.md`](hub-spec.md) §4 (`Party-1`)  
**Status:** Hardened for Fable's critical security review findings (H1–H3, M1–M4, L1–L5) and re-verified on Fly offload; ready for Fable re-review.

---

## 1. Deliverables Summary

| Component | Files | Responsibility |
| :--- | :--- | :--- |
| Dependency wiring | `Cargo.toml`, `Cargo.lock`, `crates/proto/Cargo.toml`, `scripts/check-deps.sh` | Wires `blake3` (`default-features = false`, `features = ["std"]`) and `subtle` into `proto` (both already in `Cargo.lock`; zero new external crates added). |
| Pure `PartyCore` | `crates/proto/src/party.rs`, `crates/proto/src/lib.rs` | Deterministic, integer-only, I/O-free party state machine (`unsafe_code = "forbid"`), wire codec, 13-char (65-bit) `blake3` code derivation, `subtle::ConstantTimeEq` token/secret checks, 10-minute leader grace, away non-leader eviction when full, kick + code/secret rotation with 8 retired-code aliases, CAS activity announcements, `u16` `MemberId` wrap recycling, Unicode `Cf`/invisible name filtering, and `ARPH` drain `export`/`import`. |
| Net `PartyHost` & `PartySession` | `crates/net/src/party.rs`, `crates/net/src/lib.rs` | Poll-based server driver (`PartyHost<T>`) with 10 s un-welcomed deadline, 16-connection un-welcomed cap, and `u16` `ConnId` wrap recycling; second-WebSocket client (`PartySession<T>`) compiling identically on native and `wasm32-unknown-unknown` with zero Bevy/UI deps, exponential-backoff reconnect, transparent credential adoption on `CodeRotated` / retired-code reclaim, cold revival via `PartySecret`, and 5-minute hidden-tab idle disconnect + silent auto-rejoin. |
| Relay Party Service | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs`, `crates/relay/src/main.rs`, `crates/relay/src/chan.rs` | Hosts `PartyCore` tasks on dedicated `relay-parties` thread beside `RoomCore`. Adds `POST /api/parties`, `POST /api/parties/revive`, `GET /ws/party` (and `/ws?party=`), private `/internal/owns?party=`, private `/internal/adopt?party=`, retired-code routing aliases, `fly-replay` affinity, periodic sibling revival tie-break (lower Machine ID wins), graceful drain handoff, 30 s unjoined party TTL, Ping-immune hello deadlines (also fixed in `chan.rs`), hashed party-code logs, and IPv4 `/32` + IPv6 `/64` fail-closed rate limiters with shared-NAT-safe zero-oracle auth throttling. |
| E2E Test Suite | `crates/relay/tests/party_e2e.rs` | 9 real TCP/WebSocket E2E tests covering lifecycle, kick + rotation, retired-code alias offline reclaim & kicked hijack blocking (H1), unjoined TTL & WS revival create-budget charging (H2), Ping-only hello deadline & 16 un-welcomed cap (H3), HTTP & WS cold revival, forged proof rejection, two-relay `DevProxy` `fly-replay` + drain handoff + revival tie-break, hidden-tab idle disconnect + silent auto-rejoin, cap 8, malformed frames, and shared-NAT zero-oracle rate limits. |

### Versioning Note
- `PROTO_VERSION` (room protocol) remains unchanged at `4` because `ClientMsg`, `ServerMsg`, and `RoomCore` are 100% untouched.
- Party wire messages carry `PARTY_PROTO_VERSION = 1` and `PARTY_HANDOFF_VERSION = 1` (`ARPH` magic). Per `hub-spec.md` §7 ("Version numbers are assigned by the PM when each unit lands"), the PM assigns any release-level version bump at merge/deploy time.

### Dependency Licenses (AGENTS Rule 10)
| Crate | Version | License | Usage in `proto` |
| :--- | :--- | :--- | :--- |
| `blake3` | `1.8.9` | `CC0-1.0 OR Apache-2.0` | Domain-separated `derive_key` (`PartySecret -> PartyCode` and non-reversible log fingerprints) |
| `subtle` | `2.6.1` | `BSD-3-Clause` | Constant-time equality (`ConstantTimeEq`) for `PartySecret`, `MemberToken`, and secret-to-code verification |

---

## 2. Cryptographic Construction & Constant-Time Guarantees

### 2.1 Entropy & Credential Generation
- All `PartySecret` (16 bytes) and `MemberToken` (16 bytes) values originate from OS CSPRNG (`/dev/urandom` via `relay::rooms::Entropy::bytes16`).
- `PartyCore` itself has zero RNG/clock dependencies; the host passes `fresh: [u8; 16]` on every message.

### 2.2 Storage-Free Party Code Derivation (`blake3` + `subtle`)
- **Code derivation (M3: 13 Crockford chars = 65 uniform bits):**
  ```text
  digest = blake3::derive_key("artificers party code v1", secret[0..16])
  code[i] = CROCKFORD[digest[i] & 0x1F]   for i in 0..13
  ```
  - Produces 13 Crockford base32 characters = **65 uniform bits** (zero modulo bias because `256` is a multiple of `32`).
  - Preimage resistance prevents recovering the 128-bit `PartySecret` from a public invite `PartyCode`.
  - An empty relay with zero persistent storage verifies a reviver holds `PartySecret` via `verify_party_secret(code, secret)`, which recomputes `derive_party_code(secret)` and compares all 13 bytes via `subtle::ConstantTimeEq`.
- **Constant-time token & secret comparisons everywhere:**
  - `PartySecret::eq` and `MemberToken::eq` delegate to `subtle::ConstantTimeEq`.
  - `PartyCore::find_member_by_token` scans **every** member slot (up to 8) without short-circuiting so slot position cannot leak through timing.

### 2.3 Kick Security, Rotation & Retired-Code Aliases (H1)
- Only `PartyCore.leader` can issue `PartyClientMsg::Kick(target)` (self-kick is rejected with `CannotKickSelf`).
- On kick:
  1. Target member is removed from `members` (immediately invalidating their `MemberToken`).
  2. Target's socket receives `PartyServerMsg::Kicked` and is closed immediately (never receives `CodeRotated`).
  3. `PartyCore` rotates `secret = PartySecret(fresh)` and `code = derive_party_code(&new_secret)`.
  4. `PartyCore` retains `old_code` in `retired_codes` (FIFO ring capped at `MAX_RETIRED_CODES = 8`, persisted across `ARPH` drain handoff) and emits `PartyOut::CodeRotated { old_code, new_code, evicted_code }`.
  5. The relay keeps `old_code` in `Parties.map` as a retired alias (`is_alias = true`, not double-counted in `count()`) so `/internal/owns?party=<old_code>` still returns `200`, preventing any sibling or kicked member from reviving `old_code` while the party is alive; `POST /api/parties/revive` on a retired alias returns `403 Forbidden`.
  6. `PartyServerMsg::CodeRotated { code, secret }` is sent **only** to remaining connected members.
  7. When an **offline non-kicked member** reconnects on a retired code with their valid `MemberToken`, `PartyCore` reclaims their slot and `Welcome` immediately delivers the rotated `new_code` and `new_secret` (which `PartySession` adopts and emits `PartyEvent::CodeRotated`).
  8. Any connection on a retired code **without** a valid member token (including a kicked member presenting `old_secret`) is refused with `PartyErrorCode::PartyNotFound`.
- **Documented residual behavior:** Because the relay has zero persistent storage, once the **entire** party has been empty past `PARTY_IDLE_TTL_MS` (150 s) and expired from RAM on all Machines, the retired-code alias table is also gone. After full party death, a kicked member holding `(old_code, old_secret)` could revive `old_code` as a brand-new party of 1, and an offline non-kicked member who remained disconnected past both the kick AND the entire party's expiry would only converge with that old code unless re-invited to `new_code`. While the party is alive (including across drain handoffs), offline friends are protected from hijack.

---

## 3. Trust Boundaries, Caps & Input Validation

| Boundary | Enforcement |
| :--- | :--- |
| **No PII** | Parties store only ephemeral display names (`1..=16` chars), presence enums, and 6-char room codes in RAM. Zero persistence across Machine stops. |
| **Secret, Token & Code Redaction (L2)** | `PartySecret` and `MemberToken` implement custom `Debug` outputting `[REDACTED]`. `POST /api/parties` sets `Cache-Control: no-store`. Relay logs NEVER print secrets, tokens, player names, or clear invite codes — party logs print only `party_code_log_id(code)` (8-hex non-reversible `blake3::derive_key("artificers party log id v1", code)`). |
| **Private 6PN Handoff** | `/internal/owns?party=` and `/internal/adopt?party=` are mounted **only** on the private `fly-local-6pn:8081` listener (`MAX_PARTY_ADOPT_BODY = 64 KiB`). Exported handoff bytes (tokens, secret, retired codes) are never logged or exposed publicly. `PartyCore::import` validates magic (`ARPH`), versions, constant-time `verify_party_secret`, retired codes (≤ 8, valid 13-char Crockford, unique, ≠ current), member cap, distinct non-zero `MemberId`s, valid names, valid leader, and valid room codes. |
| **Untrusted Client Frames** | `decode_party_client` enforces `PARTY_MAX_MSG = 4 KiB` before deserialization; Axum caps WS upgrade frame/message size to `16 KiB` so `PartyCore` returns `TooLarge` cleanly on slightly oversized frames while rejecting huge frames pre-allocation. `unsafe_code = "forbid"` in `proto` and `relay`. |
| **Un-welcomed Socket Hardening (H3, R1)** | Both `PartySocketEnds` (`parties.rs`) and `SocketEnds` (`chan.rs`) set `heard = true` ONLY on WebSocket Binary/Text data frames (never Ping/Pong), closing idle sockets at the 10 s hello deadline. `PartyHost` independently enforces a 10 s un-welcomed timeout and a cap of `MAX_UNWELCOMED_CONNS = 16` simultaneous un-welcomed connections per party, evicting/closing the oldest un-welcomed socket on arrival so squatters cannot block real members. |
| **Display Name & Room Code Validation (L5)** | `valid_party_name`: `1..=16` Unicode scalar values, `<= 64` UTF-8 bytes, non-whitespace-only, rejects `char::is_control`, Unicode BiDi controls, zero-width characters (`U+200B..200F`, `U+2060..206F`, `U+FEFF`, `U+00AD`, `U+034F`, `U+061C`), Hangul/Khmer invisible fillers, and Unicode tag characters. `AnnounceActivity`/`ClearActivity` enforce 6-char Crockford room codes. |
| **Presence & Leadership Integrity (M1, M2, L4)** | `online` and `Presence::Away` are strictly connection-derived; client-sent `Away` or `AtStation(>3)` is rejected. Presence updates are rate-limited to **2/sec** (`burst: 2`) in addition to the **20/sec** (`burst: 40`) message bucket. Leader migration uses a separate **10-minute** `PARTY_LEADER_GRACE_MS` (vs 10 s socket silence grace) so a hidden leader tab cannot be couped. When all 8 slots are occupied, a valid new join evicts the longest-disconnected (`Away`) non-leader slot (never the leader, never an online member). `MemberId` and `ConnId` wrap and recycle unused IDs cleanly across `u16` rollover. |
| **Per-IP Rate Limiting & Unjoined TTL (H2, L3)** | `PartyLimiter` keys IPv4 by `/32` and IPv6 by `/64` in bounded `BTreeMap` state (`MAX_RATE_IPS = 4096`). At capacity, expired entries are swept first, then ONLY the oldest non-blocked entry is evicted — if all 4096 slots are actively blocked, the limiter **fails closed** (never calls `clear()`). Caps per IP/64 per 60 s: `15` creates (charged on BOTH `POST /api/parties` AND WS cold revival `revive_and_join`), `60` WS connects, and `10` auth failures. Once auth-blocked, `POST /api/parties/revive` returns `429`, unknown/tokenless/bad-token WS probes all return `PartyErrorCode::RateLimited` identically (zero enumeration oracle), while legitimate shared-NAT members with a valid `MemberToken` still reconnect cleanly. `Fly-Client-IP` is trusted **only** when `FLY_APP_NAME` is set. Unjoined parties expire in **30 s** (`UNJOINED_PARTY_TTL_MS`), joined-then-empty parties in **150 s**. |
| **Periodic Revival Tie-Break (M4)** | On cold revival (HTTP or WS), the Machine probes siblings before creating, probes all siblings immediately after creating, and re-checks periodically (250 ms, then every 3 s for 30 s, then every 15 s) so any simultaneous or late lower-id Machine revival converges cleanly onto the lower `machine_id`. |

---

## 4. Verification Evidence (Fly Offload)

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` via flake `nix develop .#headless` on an ephemeral Fly compute host (`performance-8x`, torn down after run; zero local builds run during gaming mode).
- **Locked dependency verification:** `cargo check --locked -p sim -p content -p proto -p net -p agent -p ui -p audio -p harness -p relay` → **PASS** (`Cargo.lock` diff is strictly +2 lines under `proto`: `"blake3"` and `"subtle"`, zero new external crates).
- **Formatting & crate dependency table:** `cargo fmt --all --check` → **PASS**; `scripts/check-deps.sh` → **`check-deps: ok (10 crates)`**.
- **Clippy (`-D warnings`):** all 9 headless crates, `net --all-features`, `harness --all-features`, and `net --target wasm32-unknown-unknown --all-targets` → **PASS** (zero warnings).
- **Targeted `Party-1` suites:**
  - `cargo nextest run -p proto -p net -p relay` → **136/136 passed** (1 skipped: pre-existing ignored network test), including all `proto::party` unit/fuzz/regression tests, `net::party` loopback tests, all `relay::e2e` room tests, and all 9 real-socket `relay::party_e2e` tests (incl. H1 retired-code alias, H2 unjoined TTL + WS revival create budget, H3 Ping-only hello deadline + 16 un-welcomed cap, and L3 shared-NAT zero-oracle auth throttle).
  - `cargo test -p net --features wss` → **40/40 passed** (1 ignored).
- **Headless CI gate (`CI_HEADLESS=1 ARTIFICERS_NO_AUDIO=1 scripts/ci.sh`):**
  - Headless tests: **497/497 passed** (2 skipped).
  - `net --features wss`: **40/40 passed** (1 skipped).
  - `harness --features online -E 'binary(join_e2e)'`: **3/3 passed**.
  - INV-2 (`native` vs `wasm32-wasip1` under `wasmtime`): seeds `1`, `7`, `42` and all 3 golden replays bit-identical.
  - Result: **`=== ci: all green`**.

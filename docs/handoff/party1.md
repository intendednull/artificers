# `Party-1` Handoff & Critical Security Review Brief

**Branch:** `party1` (branched from `main` `c8182b2`)  
**Spec:** [`docs/handoff/hub-spec.md`](hub-spec.md) §4 (`Party-1`)  
**Status:** Implemented and verified on Fly Sprite; ready for mandatory critical security review before shipping (`hub-spec.md` §4.7).

---

## 1. Deliverables Summary

| Component | Files | Responsibility |
| :--- | :--- | :--- |
| Dependency wiring | `Cargo.toml`, `Cargo.lock`, `crates/proto/Cargo.toml`, `scripts/check-deps.sh` | Wires `blake3` (`default-features = false`, `features = ["std"]`) and `subtle` into `proto` (both already in `Cargo.lock`; zero new external crates added). |
| Pure `PartyCore` | `crates/proto/src/party.rs`, `crates/proto/src/lib.rs` | Deterministic, integer-only, I/O-free party state machine (`unsafe_code = "forbid"`), wire codec, `blake3` code derivation & revival verification, `subtle::ConstantTimeEq` token/secret checks, leader migration, kick + code/secret rotation, activity CAS announcements, drain `export`/`import`. |
| Net `PartyHost` & `PartySession` | `crates/net/src/party.rs`, `crates/net/src/lib.rs` | Poll-based server driver (`PartyHost<T>`) and second-WebSocket client (`PartySession<T>`), compiling identically on native and `wasm32-unknown-unknown` with zero Bevy/UI deps. Implements exponential-backoff reconnect, transparent credential rotation on `CodeRotated`, cold revival via `PartySecret`, and 5-minute hidden-tab idle disconnect + silent auto-rejoin. |
| Relay Party Service | `crates/relay/src/parties.rs`, `crates/relay/src/lib.rs`, `crates/relay/src/main.rs` | Hosts `PartyCore` tasks on dedicated `relay-parties` thread beside `RoomCore`. Adds `POST /api/parties`, `POST /api/parties/revive`, `GET /ws/party` (and `/ws?party=`), private `/internal/owns?party=`, private `/internal/adopt?party=`, `fly-replay` affinity, sibling revival tie-break (lower Machine ID wins), graceful drain handoff, and per-IP rate limits. Zero changes to `/api/rooms`, `/ws?room=`, or `RoomCore`. |
| E2E Test Suite | `crates/relay/tests/party_e2e.rs` | Real TCP/WebSocket tests across single and two-machine (`DevProxy`) relays covering join/presence/activity, kick + rotation, HTTP & WS cold revival, forged proof rejection, `fly-replay` + drain handoff + revival tie-break, hidden-tab idle disconnect + silent auto-rejoin, cap 8, malformed frames, and per-IP rate limiting. |

### Versioning Note
- `PROTO_VERSION` (room protocol) remains unchanged at `4` because `ClientMsg`, `ServerMsg`, and `RoomCore` are 100% untouched.
- Party wire messages carry their own `PARTY_PROTO_VERSION = 1` and `PARTY_HANDOFF_VERSION = 1` (`SPPH` magic). Per `hub-spec.md` §7 ("Version numbers are assigned by the PM when each unit lands"), the PM may bump `PROTO_VERSION` at merge/deploy time if desired for lockstep release tagging.

### Dependency Licenses (AGENTS Rule 10)
| Crate | Version | License | Usage in `proto` |
| :--- | :--- | :--- | :--- |
| `blake3` | `1.8.9` | `CC0-1.0 OR Apache-2.0` | Domain-separated `derive_key` (`PartySecret -> PartyCode`) and keyed MAC (`RevivalProof`) |
| `subtle` | `2.6.1` | `BSD-3-Clause` | Constant-time equality (`ConstantTimeEq`) for `PartySecret`, `MemberToken`, `RevivalProof`, and code verification |

---

## 2. Cryptographic Construction & Constant-Time Guarantees

### 2.1 Entropy & Credential Generation
- All `PartySecret` (16 bytes) and `MemberToken` (16 bytes) values originate from OS CSPRNG (`/dev/urandom` via `relay::rooms::Entropy::bytes16`).
- `PartyCore` itself has zero RNG/clock dependencies; the host passes `fresh: [u8; 16]` on every message.

### 2.2 Storage-Free Party Code Derivation & Revival Proof (`blake3` + `subtle`)
- **Code derivation:**
  ```text
  digest = blake3::derive_key("runebreak party code v1", secret[0..16])
  code[i] = CROCKFORD[digest[i] & 0x1F]   for i in 0..10
  ```
  - Produces 10 Crockford base32 characters = **50 uniform bits** (zero modulo bias because `256` is a multiple of `32`).
  - Preimage resistance prevents recovering the 128-bit `PartySecret` from a public invite `PartyCode`.
  - An empty relay with zero persistent storage verifies a reviver holds `PartySecret` via `verify_party_secret(code, secret)`, which recomputes `derive_party_code(secret)` and compares all 10 bytes via `subtle::ConstantTimeEq`.
- **Keyed Revival MAC (`RevivalProof`):**
  ```text
  key   = blake3::derive_key("runebreak party revival proof v1", secret[0..16])
  proof = blake3::keyed_hash(key, code.as_bytes())   // 32 bytes
  ```
  - Verified in constant time via `RevivalProof::eq` (`subtle::ConstantTimeEq`).
- **Constant-time token & secret comparisons everywhere:**
  - `PartySecret::eq`, `MemberToken::eq`, and `RevivalProof::eq` all delegate to `subtle::ConstantTimeEq`.
  - `PartyCore::find_member_by_token` scans **every** member slot (up to 8) without short-circuiting so slot position cannot leak through timing.

### 2.3 Kick Security & Rotation
- Only `PartyCore.leader` can issue `PartyClientMsg::Kick(target)` (self-kick is rejected with `CannotKickSelf`).
- On kick:
  1. Target member is removed from `members` (immediately invalidating their `MemberToken`).
  2. Target's socket receives `PartyServerMsg::Kicked` and is closed immediately (never receives `CodeRotated`).
  3. `PartyCore` rotates `secret = PartySecret(fresh)` and `code = derive_party_code(&new_secret)`.
  4. `PartyCore` emits `PartyOut::CodeRotated { old_code, new_code }`; the relay atomically removes `old_code` and inserts the handle under `new_code` in `Parties.map`.
  5. `PartyServerMsg::CodeRotated { code, secret }` is sent **only** to remaining connected members.
- **Residual behavior documented:** A kicked member who still holds `(old_code, old_secret)` cannot join the rotated party (even if they learn `new_code`, their old token and old secret are both rejected). If they revive `old_code` with `old_secret`, they create an isolated empty party of 1 completely separate from the real party at `new_code`. A non-kicked member who was offline (`Away`) during a kick will need the new invite code to rejoin, which is inherent to account-free code rotation.

---

## 3. Trust Boundaries, Caps & Input Validation

| Boundary | Enforcement |
| :--- | :--- |
| **No PII** | Parties store only ephemeral display names (`1..=16` chars), presence enums, and 6-char room codes in RAM. Zero persistence across Machine stops. |
| **Secret & Token Redaction** | `PartySecret`, `MemberToken`, and `RevivalProof` implement custom `Debug` outputting `[REDACTED]`. HTTP `POST /api/parties` sets `Cache-Control: no-store`. Relay logs emit only `(machine, party_code, outcome, via/target)` — never secrets, tokens, or player names. |
| **Private 6PN Handoff** | `/internal/owns?party=` and `/internal/adopt?party=` are mounted **only** on the private `fly-local-6pn:8081` listener (`MAX_PARTY_ADOPT_BODY = 64 KiB`). Exported handoff bytes (which contain tokens and the party secret) are never logged and never exposed on the public listener. `PartyCore::import` verifies magic (`SPPH`), versions, constant-time `verify_party_secret`, member caps, monotonic unique non-zero `MemberId`s, valid names, valid leader, and valid room codes. |
| **Untrusted Client Frames** | `decode_party_client` enforces `PARTY_MAX_MSG = 4 KiB` before deserialization; Axum caps WS upgrade frame/message size to `16 KiB` so `PartyCore` returns `TooLarge` cleanly on slightly oversized frames while rejecting huge frames pre-allocation. Malformed/unknown-tag/trailing-byte frames return `Malformed` and close the socket. `unsafe_code = "forbid"` in `proto` and `relay`. |
| **Display Name & Room Code Validation** | `valid_party_name`: `1..=16` Unicode scalar values, `<= 64` UTF-8 bytes, non-whitespace-only, rejects `char::is_control` and Unicode BiDi override/isolate controls (`U+200E..200F`, `U+202A..202E`, `U+2066..2069`). `AnnounceActivity`/`ClearActivity` normalize and enforce 6-char Crockford room codes. |
| **Presence Integrity** | `online` and `Presence::Away` are strictly connection-derived; client-sent `Presence::Away` or unknown `AtStation(>3)` is rejected (`Malformed`). Presence updates are rate-limited to **2/sec** (`burst: 2`) per member in addition to the general **20/sec** (`burst: 40`) message bucket. |
| **Member & Capacity Caps** | `MAX_PARTY_MEMBERS = 8` (clamped in `PartyCore::new` and `PartyCore::import`). Machine-wide party count capped at `max_rooms` (default `300`), replaying `fly-replay: elsewhere=true` when full or draining. |
| **Per-IP Rate Limiting & Anti-Enumeration** | `PartyLimiter` uses bounded `BTreeMap<IpAddr, WindowEntry>` (max `4096` IPs per bucket) to cap per IP per 60 s: `15` creates (`POST /api/parties`), `60` WS connects (`GET /ws/party`), and `10` auth failures (`PartyNotFound`, `BadToken`, `BadRevivalProof`, failed `/api/parties/revive` -> `429 Too Many Requests`). `Fly-Client-IP` is trusted **only** when `FLY_APP_NAME` is set (preventing header spoofing outside Fly Proxy). |
| **Simultaneous Revival Tie-Break** | On cold revival (HTTP or WS), the Machine probes siblings before creating, probes all siblings immediately after creating, and runs a 250 ms post-revival re-check; if any sibling with a lower `machine_id` also owns the code, the higher-id Machine evicts its copy and closes sockets so all clients converge via `fly-replay` onto the lower `machine_id`. |
| **Revive Body Parsing** | `POST /api/parties/revive` enforces `DefaultBodyLimit::max(1024)` and uses a strict zero-dependency flat-JSON parser (`parse_revive_json`) rejecting unknown fields, duplicates, escapes, and control characters. |

---

## 4. Verification Evidence (Fly Offload)

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` via flake `nix develop .#headless` on an ephemeral Fly compute host (`performance-8x`, torn down after run; zero local builds run during gaming mode).
- **Locked dependency verification:** `cargo check --locked -p sim -p content -p proto -p net -p agent -p ui -p audio -p harness -p relay` → **PASS** (`Cargo.lock` diff is strictly +2 lines under `proto`: `"blake3"` and `"subtle"`, zero new external crates).
- **Formatting & crate dependency table:** `cargo fmt --all --check` → **PASS**; `scripts/check-deps.sh` → **`check-deps: ok (10 crates)`**.
- **Clippy (`-D warnings`):** headless crates (`sim`, `content`, `proto`, `net`, `agent`, `ui`, `harness`, `relay`, `audio`), `net --all-features`, `harness --all-features`, and `net --target wasm32-unknown-unknown --all-targets` → **PASS** (zero warnings).
- **Targeted `Party-1` suites:**
  - `cargo nextest run -p proto -p net -p relay` → **129/129 passed** (1 skipped: pre-existing ignored network test), including all `proto::party` unit/fuzz tests, `net::party` loopback tests, all `relay::e2e` room tests, and all 6 real-socket `relay::party_e2e` tests.
  - `cargo test --doc -p proto -p net -p relay` → **PASS**.
  - `cargo test -p net --features wss` → **39/39 passed** (1 ignored).
- **Headless CI gate (`CI_HEADLESS=1 RUNEBREAK_NO_AUDIO=1 scripts/ci.sh`):**
  - Headless tests: **490/490 passed** (2 skipped).
  - `net --features wss`: **39/39 passed** (1 skipped).
  - `harness --features online -E 'binary(join_e2e)'`: **3/3 passed**.
  - INV-2 (`native` vs `wasm32-wasip1` under `wasmtime`): seeds `1`, `7`, `42` and all 3 golden replays bit-identical.
  - Result: **`=== ci: all green`**.
  - *(Note: `CI_HEADLESS=1` is the standard CI mode for tracks that do not touch `crates/client`; full Bevy/trunk/P2P browser CI runs at PM merge time.)*

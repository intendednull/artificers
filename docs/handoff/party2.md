# `Party-2` Handoff & Critical Security Review Brief

**Branch:** `party2-ui` (merged with `main` `0d1d065`)  
**Spec:** [`docs/handoff/hub-spec.md`](hub-spec.md) §4 (`Party-2`) & [`docs/handoff/party1.md`](party1.md)  
**Status:** Rebased onto `main` (`0d1d065`), Fable review follow-ups complete, all gates green; ready for Fable Leave-diff sign-off & merge.

---

## 1. Deliverables Summary & File Ownership

Zero `Cargo.toml` / `Cargo.lock` / `flake.*` edits. Zero edits to `crates/sim`, `crates/audio`, `crates/relay`, `hud.rs`, `forge.rs`, `canvas.rs`, or `wardrobe.rs`.

| Component | Files | Responsibility |
| :--- | :--- | :--- |
| Browser Party JS Bridge | `crates/client/src/party.js`, `web/index.html` | Early `<head>` URL invite reader + `history.replaceState` secret scrubber, one-shot invite handoff closure, `sessionStorage` (`artificers.party.v1`) helpers, `POST /api/parties` (`cache: 'no-store'`), and `visibilitychange` + `pagehide` + wall-clock `Date.now()` + inline Blob Web Worker hidden-tab heartbeat. |
| Client `PartySession` Driver | `crates/client/src/party.rs`, `crates/client/src/main.rs` | `PartyPlugin`, `ClientParty` (`PartyService`), `PartyRuntime` wrapping `net::PartySession<AnyTransport>`, `HttpPartyEndpoint`, credential codec (`format_party_record` / `parse_party_record`), boot auto-join/auto-rejoin, hidden-tab 5-minute idle disconnect & OS-frozen return guard, and unit tests. |
| Pure Party UI Model | `crates/ui/src/model/party.rs`, `crates/ui/src/model/mod.rs`, `crates/ui/src/ids/registry.rs`, `crates/ui/src/lib.rs`, `crates/ui/src/shell.rs`, `crates/ui/src/walk.rs` | Pure Bevy-free `PartyUiState` (credentials never enter `UiSnapshot`), 24 fixed + 2 indexed `QaId`s, `LoopbackParty` (`proto::PartyCore`-backed deterministic service for headless suites), `FollowPrompt` (`3-2-1` countdown), Quick Duel Relay upgrade for ≥2-member parties, and `Suite H` / Mobile `Suite G` coverage. |
| Runic Artifice Party Renderer | `crates/client/src/ui_view/party.rs`, `crates/client/src/ui_view/{mod,core,layout,view}.rs`, `crates/client/src/shell.rs` | Persistent Party Banner (Title/Lobby/Creative), Party Panel modal (`modal.party`), floating `3-2-1` Follow Banner (`panel.party.follow`), procedural 9×7 pixel leader crown, colored presence pills, monospace 13-char party codes (`Theme::mono_font`), `#p=` clipboard link expansion, and universal `.tip()` tooltips. |
| Automated Suites & 2-Seat E2E | `tests/ui/suite_h_party.json`, `tests/ui/mobile/suite_g_phone_play.json`, `scripts/party-e2e.mjs`, `scripts/ui-walk.mjs` | Headless + Desktop Chromium Suite H, Mobile `844×390` Suite G Party flows, and 2-seat real-relay Chromium E2E test (`--party`). |

---

## 2. Credential Storage Hygiene

- **Storage scope (`sessionStorage`, key `artificers.party.v1`):**
  - Reconnect credentials (`{ code, token, secret, origin, saved_at_ms }`) are stored strictly in browser tab-scoped `window.sessionStorage` rather than cross-tab `localStorage`.
  - **Why `sessionStorage`:**
    1. Prevents two tabs on the same browser from clobbering the same `MemberToken` (which would trigger a kick/reclaim loop in `PartyCore::reclaim_member`).
    2. Survives in-tab page reloads (including WebGL context loss recovery).
    3. Satisfies `hub-spec.md` §0 ("no storage of parties across days") automatically on browser/tab close, reinforced by an explicit `MAX_PARTY_CRED_AGE_MS = 12h` eviction check in `parse_party_record`.
- **Origin & cryptographic verification on load (`parse_party_record`):**
  - Rejects any stored record whose `origin` does not match the current `window.location.origin`.
  - Validates 13-char Crockford `PartyCode`, 32-hex `MemberToken`, and 32-hex `PartySecret`, and checks `verify_party_secret(&code, &secret)` (`blake3` + `subtle::ConstantTimeEq`) before trusting the record.
  - Corrupt, expired (`> 12h`), or mismatched records are immediately discarded and cleared.
- **Clean erasure on Leave, Kick, or fatal refusal:**
  - Explicit `Leave`, `PartyEvent::Kicked`, and fatal refusals (`BadToken`, `BadRevivalProof`, `PartyNotFound`, `PartyClosed`, `PartyFull`) immediately call `web::storage_clear()` (`sessionStorage.removeItem('artificers.party.v1')`).
  - On `PartyEvent::CodeRotated` (when another member is kicked), the updated `(new_code, token, new_secret)` is atomically overwritten in `sessionStorage`.
- **Zero credential leakage:**
  - `PartySecret` and `MemberToken` NEVER enter `UiSnapshot`, `UiNode`, `window.__artificers_ui`, `window.__artificers_party`, or `console.*` logs.
  - `POST /api/parties` uses `cache: 'no-store'` and never logs response bodies.
  - `scripts/party-e2e.mjs` intercepts every `console.{log,info,warn,error,debug}` call on both Chromium tabs and explicitly fails the suite if any `PartySecret` or `MemberToken` hex string appears in console logs, URL bar, or `window.__artificers_party`.

---

## 3. Invite Links & Immediate URL-Bar Secret Scrubbing

- **Incoming invite links (`#p=<code>` / `?party=<code>` only; `hub-spec.md` §4.3):**
  - Invite links **never** carry, parse, or accept `PartySecret` (either via URL query/fragment or pasted into `input.party.code`). Only our own device-local `sessionStorage` record supplies `PartySecret` for same-tab reload or cold revival.
  - An early inline `<script>` in `web/index.html` (`<head>`, running **before** WASM download or music prefetch) reads `party`/`p` from both query and hash parameters and **defensively** deletes `party`, `p`, and any stray `secret` from both query and hash.
  - Immediately calls `window.history.replaceState(null, '', url.href)` (using an absolute same-origin URL after mutating `url.search` & `url.hash` so paths beginning with `//` never throw) to strip invite params and any stray `secret` while preserving unrelated query/hash params (e.g. `?party_idle_ms=...`, `?debug=gpu`).
  - The parsed `{ party: code }` is held in a private closure (`window.__artificers_take_party_invite`) that nulls its reference and deletes itself from `window` the instant WASM consumes it (`PartyRuntime::boot_auto_join`).
  - `crates/client/src/party.js` (`party_take_url_invite`) repeats the same `url.href` `history.replaceState` scrub as defense in depth if `web/index.html` was bypassed.
  - If a user pastes a URL containing a stray `secret=` parameter into `input.party.code`, `parse_party_invite_input` (`crates/ui/src/model/party.rs`) immediately strips and discards `secret=`, retaining only the normalized code in the visible text box.
- **Outgoing `Copy Invite Link` (`{origin}/#p=<13-char-code>`):**
  - Per `hub-spec.md` §4.3, `Copy Invite Link` copies `{origin}/#p=<13-char-code>` **without** `PartySecret`.
  - **Security rationale:** `PartyCore::hello` allows a holder of `PartySecret` to bypass `open: false` (for legitimate cold revival), so neither emitting nor accepting `PartySecret` in invite links guarantees that toggling `Open to Invites = Off` blocks new joins and that secrets never enter chat logs, HTTP access logs, or browser history.

---

## 4. Mandatory 5-Minute Hidden-Tab Idle Disconnect & Silent Auto-Rejoin

- **Why Bevy `Update` / `setTimeout` alone is insufficient:** Browsers suspend `requestAnimationFrame` (freezing Bevy's `Update` schedule) and throttle main-thread timers in hidden/background tabs.
- **Architecture (`crates/client/src/party.js` + `crates/client/src/party.rs`):**
  1. `document.addEventListener('visibilitychange', ...)` fires immediately when `document.visibilityState` transitions to `'hidden'` or `'visible'`, passing wall-clock `Date.now()` directly into `PartyRuntime::on_hidden(now)` / `PartyRuntime::on_visible(now)`.
  2. When hidden with an active party session, `party.js` spawns a lightweight inline Blob **Web Worker** heartbeat (`startHiddenHeartbeat()`, with a `setInterval` fallback under strict CSP) that invokes `PartyRuntime::pump(Date.now())` every `1.5 s` independently of `requestAnimationFrame`.
  3. Each tick computes wall-clock elapsed time (`Date.now() - hidden_since_ms`) — keeping the WebSocket alive with keepalive Ping/Pong for the first `4m 59s`, and at `>= 300_000 ms` (`DEFAULT_HIDDEN_IDLE_MS`) `PartySession::pump` closes the WebSocket cleanly, transitions to `PartySessionState::IdleHidden`, and returns `stop_worker = true` so `party.js` terminates the Web Worker and revokes its Blob URL immediately.
  4. **OS-frozen mobile tab guard:** If a mobile OS suspends even Web Workers past 5 minutes, `PartyRuntime::on_visible(now)` checks `now.saturating_sub(since) >= idle_limit` first, drives `s.pump(now)` to tear down any stale OS socket cleanly into `IdleHidden`, and immediately calls `s.on_visible(now)` to silently auto-rejoin (or cold-revive if the party idled out on the relay) preserving `MemberId`.
  5. **`pagehide` & `pageshow` (`bfcache`) handlers:** `pagehide` closes the socket cleanly on navigation while keeping `sessionStorage` intact; `pageshow` checks `e.persisted` and triggers `onVisibleFn(Date.now())` so back/forward-cache restores rejoin cleanly.
  6. **Test override clamp:** `?party_idle_ms=<N>` is clamped strictly to `200..=300_000 ms` in BOTH `party.js` (`computeIdleOverrideMs`) and `party.rs` (`PartyRuntime::set_hidden_idle_ms`) — tests can shorten the threshold for fast Chromium E2E runs, and a URL parameter can **never** extend the idle ceiling past 5 minutes.
- **Proof:**
  - Native unit test `party::tests::hidden_tab_wall_clock_five_min_disconnect_and_silent_auto_rejoin` verifies: (a) 1 s worker ticks keep the session `Connected` through `4m 59s`, (b) at exact `5m 00s` (`300_000 ms`) the socket closes cleanly (`IdleHidden`, `welcomed_connections() == 0`, worker stopped), (c) tab return silently auto-rejoins the same `MemberId`, and (d) an OS-frozen 6-minute tab with zero ticks cleanly drops the stale socket and silently auto-rejoins on `on_visible`.
  - Real Chromium 2-seat E2E (`scripts/party-e2e.mjs`) verifies Web Worker disconnect at `?party_idle_ms=1500`, `worker_active === false`, Seat 1 observing `[Away]`, and Seat 2 silently auto-rejoining on `visibilitychange -> visible` (`rejoins >= 1`) with Seat 1 observing `[In Hub]`.

---

## 5. Launch Match Together & Party UX

- **Persistent Party Banner:** Visible across Title (Desktop & Mobile), Lobby Room, Spellcraft, World Canvas, and Pixel Wardrobe (Desktop; compact Party chip with badge count on Mobile so action bars stay uncluttered). Shows leader crown, member presence badges (`In Hub`, `In Lobby`, `Crafting`, `Practice`, `In Match`, `Away`), monospace 13-char code, and `Copy Invite` with copy toast.
- **Party Panel (`modal.party`):** Solo view (Display Name, `Create Party`, `Join by Code` / `Paste` / `Join Party`) and Connected view (Status badge, monospace Party Code, `Copy Invite Link`, member roster with leader crown & presence pills, leader-only `Promote` / `Kick`, leader toggles `Open to Invites` & `Members Can Launch`, and `Leave Party`).
- **Launch Match Together:** When the leader (or any member when `Members Can Launch` is on) enters a Relay room — or clicks **Quick Duel** while in a ≥2-member party (automatically creating a Relay 1v1 room instead of a local-only room) — the client announces the 6-char room code via `PartyClientMsg::AnnounceActivity { kind: Game, room }`. Other party members receive the floating **`3-2-1` Follow Banner** (`panel.party.follow`) with `Join Now` (instant join) and `Sit Out` (dismiss), or auto-join when the 3-second countdown hits 0. Leaving the lobby or match returns every member to Title with the party 100% intact.

---

## 6. Verification Evidence (Fly Sprite Offload)

All builds, CI, Desktop/Mobile Chromium walks, and 2-seat real-relay E2E ran on an ephemeral Fly Sprite (`nix develop`, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `ARTIFICERS_NO_AUDIO=1`), torn down immediately after completion.

1. **Full CI (`scripts/ci.sh`):**
   - `cargo fmt --all --check` → **PASS**
   - `scripts/check-deps.sh` → **`check-deps: ok (10 crates)`**
   - `scripts/check-wasm-bindgen.sh` → **`check-wasm-bindgen: ok`** (`0.2.126` pinned across crate/lock/cli/trunk/flake)
   - `cargo clippy --workspace --all-targets -- -D warnings`, `clippy -p harness -p net --all-features`, `clippy -p net --target wasm32-unknown-unknown --all-targets` → **PASS (0 warnings)**
   - Headless + native client `nextest` (`-p ui -p client`: **144/144 passed**, including `party::tests::hidden_tab_wall_clock_five_min_disconnect_and_silent_auto_rejoin` proving 4m59s keepalive, exact 5m00s `IdleHidden` close, silent auto-rejoin preserving `MemberId`, and OS-frozen 6m tab recovery) → **PASS**
   - `trunk build` → **PASS (0 warnings)**
   - `scripts/p2p-proof.sh` → **`p2p-proof: all green`**
   - INV-2 (`native` vs `wasm32-wasip1` under `wasmtime`): seeds `1`, `7`, `42` and all 3 golden replays bit-identical → **`=== ci: all green`**
2. **Desktop Chromium UI Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
   - All 8 suites PASS (Suites A–F, **`Suite H — Global Persistent Party, Invite Links & Match Follow` (91 steps)**, real match, Music-1, Keys-1).
   - **UI-2 coverage:** `visible 419/419 (100%)`, `activated 303/303 (100%)`, `43 exempt`.
   - **UI-8 layout findings:** **`0`** (zero overlaps, zero viewport escapes).
   - **UI-10 console errors:** **`0`**.
3. **Mobile Landscape Chromium UI Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`):**
   - **`Suite G — Phone Landscape Play-First (CompactTouch)` (506 steps, incl. full Party flows)** + Music-1 + Mobile DOM & Multi-Touch Real Checks → **PASS**.
   - **UI-2 coverage:** `visible 298/298 (100%)`, `activated 189/189 (100%)`, `33 exempt`.
   - **UI-8 layout findings at `844×390`:** **`0`** (all touch targets ≥ 44 px, zero overlaps).
   - **UI-10 console errors:** **`0`**.
4. **2-Seat Real-Relay Party E2E (`node scripts/ui-walk.mjs --party`, two relays `m-a`/`m-b` + `dev-proxy` `fly-replay`):**
   - Seat 1 creates party (`POST /api/parties` + `/ws/party?party=...`), `sessionStorage['artificers.party.v1']` verified (`code`, 32-hex `token`, 32-hex `secret`, `origin`).
   - Seat 2 navigates to `?party=<code>&secret=<hex>&party_idle_ms=1500` → **`history.replaceState` strips `party` & `secret` immediately while preserving `?party_idle_ms=1500`**; auto-joins via `fly-replay` (`m-b -> m-a`); both tabs report `member_count === 2`.
   - Presence sync verified live (`In Hub` ↔ `Crafting` ↔ `In Lobby`).
   - Hidden-tab Web Worker idle disconnect verified (`visibilitychange -> hidden` → `state === 'idle_hidden'`, `idle_disconnects >= 1`, `worker_active === false`, Seat 1 sees `[Away]`); `visibilitychange -> visible` → silent auto-rejoin (`state === 'connected'`, `rejoins >= 1`, Seat 1 sees `[In Hub]`).
   - Launch Match Together verified: Seat 1 Quick Duel creates Relay room, Seat 2 receives `3-2-1` Follow Banner (`panel.party.follow`), clicks `Join Now`, both land in the exact same Relay lobby, and both return to Title with the Party 100% intact.
   - Leader Kick verified: party code rotates cleanly (`old -> new` on relay), kicked Seat 2 returns to solo with `sessionStorage['artificers.party.v1'] === null`.
   - Security hygiene audit: **0 secrets or tokens** in console logs, URL bar, or `window.__artificers_party`; **0 console errors**.
5. **Visual Inspection:** Pulled Desktop (`1280×720`), Mobile (`844×390`), and 2-seat E2E screenshots (`modal.party` solo/invite/2-seat/rotated, persistent Party Banner, `3-2-1` Follow Banner, Lobby together) and inspected every screenshot visually. Caught and fixed a tofu glyph (`★`) in Lobby's plain-text `list.party.members` summary (replaced with plain ASCII `[Leader]`), re-verified cleanly.

---

## 7. Fable Security Review Hardening (Follow-Up Commit on Top of `2d9092e`)

All blocking, medium, and low items from Fable's critical security review of `2d9092e` are addressed in a single clean commit on top of `2d9092e` with permanent regression tests:

| Finding | Severity | Fix | Permanent Regression Test |
| :--- | :--- | :--- | :--- |
| **B1 — Duplicate-Tab Reconnect Storm** | High (Blocking) | `crates/net/src/party.rs` only resets backoff/drop counters after a sustained `Welcome` (`STABLE_WELCOME_MS = 3_000 ms`). After `MAX_RAPID_WELCOME_DROPS = 3` rapid non-draining post-welcome closes, `PartySession` halts permanently in `PartyFailure::ReplacedByAnotherTab` (never auto-retrying; `Draining` closes exempt). `crates/client/src/party.rs` drops the session and surfaces `"Party is open in another tab"`. | `crates/net/tests/party_duplicate_tab.rs` (`duplicate_tab_stops_reclaim_storm_in_single_digit_dials`, `duplicate_tab_after_ten_minutes_still_halts_cleanly`, `relay_draining_closes_do_not_trigger_replaced_by_another_tab`) |
| **B2 — Live Match Pull-Out & `Sit Out` Persistence** | Medium (Blocking) | `crates/ui/src/model/party.rs`: `party_on_screen_changed`, `party_tick`, and `accept_party_follow` all re-check `matches!(self.screen, Screen::Match { sandbox: false })`, immediately clearing/suppressing any follow prompt mid-match (never emitting `LeaveRoom` + `JoinRoom`). Clicking `Sit Out` sets persistent `follow_opted_out = true` so all subsequent launches (even after `PartyState.game` clears & re-announces) render prompt-only (`"… · Join when ready"`, `auto_join: false`) until the player manually clicks `Join Now` or leaves/rejoins the party. | `crates/ui/tests/party_follow_guards.rs` (`follow_countdown_does_not_pull_player_out_of_live_match`, `sit_out_persists_across_clear_and_reannounce_until_manual_join_or_leave`) |
| **M1 — Drop `secret` from Links Entirely** | Medium | `web/index.html`, `crates/client/src/party.js`, `crates/client/src/party.rs`, and `crates/ui/src/model/party.rs` stop accepting `secret` in query, fragment, or pasted invite links (`#p=<code>` only per `hub-spec.md` §4.3) while still defensively scrubbing any stray `secret` parameter from the URL bar and pasted input. Updated `scripts/party-e2e.mjs` to navigate Seat 2 via `#p=<code>` with a stray `?secret=` to prove defensive scrub without consumption. | `party::tests::boot_invite_json_parses_code_and_ignores_secret`, `model::party::tests::invite_parser_strips_and_discards_secret`, `scripts/party-e2e.mjs` |
| **M2 — Normalize `PartyState.game`** | Medium | `crates/ui/src/model/party.rs` validates `PartyState.game` through `proto::normalize_activity_room_code` in both `sync_follow_from_state` and `accept_party_follow` before creating a prompt or emitting `UiEffect::JoinRoom`. | `crates/ui/tests/party_follow_guards.rs` (`invalid_party_game_room_code_is_ignored`) |
| **Low #1 — Absolute `url.href` in `replaceState`** | Low | `web/index.html` and `crates/client/src/party.js` mutate `url.search` and `url.hash` and pass `url.href` to `window.history.replaceState` so paths starting with `//` never throw a cross-origin `SecurityError`. | Verified by `scripts/party-e2e.mjs` URL scrub check |
| **Low #2 — `pageshow` (`bfcache`) Rejoin** | Low | `crates/client/src/party.js` registers a `window.addEventListener('pageshow', (e) => { if (e && e.persisted) ... })` listener alongside `visibilitychange` so back/forward-cache restores rejoin cleanly. | JS syntax check + Chromium E2E |

---

## 8. Post-Review Follow-Up & Rebase onto `main` (`0d1d065`)

### Why the Three Timing Constants Changed in `7f531ec` (N3)

- **`INITIAL_JOIN_GIVE_UP_MS` (`4 s → 10 s`) and `INITIAL_CONNECT_DEAD_MS` (`4 s → 8 s`) in `crates/net/src/party.rs`:** Give initial cold-start joins (especially across `fly-replay` hops or under SwiftShader/high-load browser startup) enough headroom for TCP/TLS + WebSocket upgrade + `fly-replay` + `Hello → Welcome` instead of timing out mid-handshake at 4 s, while keeping steady-state `dead_ms` and `give_up_ms` unchanged.
- **Boot auto-join frame delay (`2 → 5` frames) in `crates/client/src/party.rs` (`pump_party_into_ui`):** Defers URL-invite / `sessionStorage` auto-join until Bevy's cold-start shader/pipeline compilation settles so the initial WebSocket connect handshake never races a first-frame main-thread stall. (URL invite & stray-secret scrubbing already ran synchronously in `web/index.html` `<head>` before WASM downloaded.)

### Approved Follow-Up Changes

1. **Invite-Link Party Switch Best-Effort `Leave` (`crates/client/src/party.rs`):** When `boot_auto_join` (`PartyRuntime::boot_join`) receives a URL invite code that differs from the stored `sessionStorage` credentials, it clears `sessionStorage` and launches a parallel fire-and-forget `PendingLeave` socket to the abandoned party using `token: Some(old_creds.token)` and **`secret: None`** (so an expired old party is never cold-revived and a kicked slot is never re-allocated) with a 3 s hard timeout (`BEST_EFFORT_LEAVE_TIMEOUT_MS`). Upon `Welcome`, it sends `PartyClientMsg::Leave` and closes immediately so the old party drops the member and migrates leadership right away instead of keeping a 10-minute offline ghost; if the old party/relay is gone, refused, or unreachable, it closes silently without delaying or emitting errors to the new party join. Permanent regression tests: `party::tests::invite_link_party_switch_sends_leave_to_old_party` and `party::tests::invite_link_party_switch_does_not_delay_when_old_party_unreachable_or_gone`.
2. **N1 (`crates/net/src/party.rs`):** `PartySession::lost()` now applies the 3 s `STABLE_WELCOME_MS` reset (`attempts = 0`, `lost_at = None`, `rapid_welcome_drops = 0`) at the top of `lost()` before checking `give_up_ms`, so a slow/throttled tab observing a socket close before pumping never gives up early. Permanent regression test: `crates/net/tests/party_duplicate_tab.rs` (`stable_welcome_resets_before_lost_on_slow_tab`).
3. **N2 (`docs/playtest/known-issues.md`):** Added a concise §3 note documenting that `ReplacedByAnotherTab` is a heuristic (three rapid non-draining drops within 3 s of `Welcome` end the session without auto-retry).
4. **Rebase / Merge onto `main` (`0d1d065`) & E2E Stability:** Merged `main` (`0d1d065`) per-hunk, keeping both `Modal::Party` and `Modal::Anvil` (`Items-2`), `PaintPlugin`, `Fix-CombatStats` HUD fields, and all suites intact. Added a 600 ms pause before Seat 2's return-to-Title presence update in `scripts/party-e2e.mjs` so non-`--shots` runs respect `PARTY_PRESENCE_RATE` (2/s, burst 2).

### Fresh Verification Gate Results (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `ARTIFICERS_NO_AUDIO=1`)

1. **`scripts/ci.sh`:** **`=== ci: all green`** — `cargo fmt --check`, `check-deps` (10 crates), `license-audit` (643/643 crates, 0 drift, hygiene ok), `check-wasm-bindgen` (`0.2.126` / `wasm-opt` 129), all 3 `clippy -D warnings` passes, all headless + `wss` + `online` + native client tests, `trunk build` (0 warnings), `p2p-proof: all green`, and INV-2 bit-identical across seeds `1`, `7`, `42` and all 3 golden replays.
2. **`cargo nextest run --locked -p client` & `-p net --test party_duplicate_tab`:** **`114 passed, 0 skipped`** (`client`, including both new invite-link switch `Leave` tests) and **`4 passed, 0 skipped`** (`net::party_duplicate_tab`, including `stable_welcome_resets_before_lost_on_slow_tab`).
3. **Desktop Chromium UI Walk (`node scripts/ui-walk.mjs`, `1280×720`, Fly Sprite):** **PASS** — all 10 suites (`A–F`, `Suite H — Global Persistent Party` 91 steps, `Suite K — 16×16 Anvil` 113 steps, `Suite D (real)` 51 steps, `Suite F (real)` 53 steps) + `Music-1` + `Keys-1` + `P0B Trial Lab`; **UI-2** `visible 474/474 (100%)`, `activated 354/354 (100%)`, `43 exempt`; **UI-8** `0` layout findings; **UI-10** `0` console errors.
4. **Mobile Landscape Chromium UI Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`, Fly Sprite):** **PASS** — `Suite G — Phone Landscape Play-First` (513 steps) + `Music-1` + `Mobile DOM & Multi-Touch Real Checks`; **UI-2** `visible 298/298 (100%)`, `activated 189/189 (100%)`, `33 exempt`; **UI-8** `0` layout findings; **UI-10** `0` console errors.
5. **2-Seat Real-Relay Party E2E (`node scripts/ui-walk.mjs --party`, Fly Sprite):** **PASS (`22.1s`)** — creation, `sessionStorage` check, `#p=<code>` + stray `?secret=` defensive URL scrub, `fly-replay` 2-seat join, live presence sync, hidden-tab Web Worker idle disconnect (`[Away]`) + silent auto-rejoin (`[In Hub]`), Quick Duel Launch Match Together + `3-2-1` Follow Banner + Lobby together + Title intact, Leader Kick + code rotation + kicked creds wipe, **0 secret/token leaks**, **0 console errors**.

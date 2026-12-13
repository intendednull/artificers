# `Party-2` Handoff & Critical Security Review Brief

**Branch:** `party2-ui` (branched from `main` `ffc5d60` + `UX-0` `2896550`)  
**Spec:** [`docs/handoff/hub-spec.md`](hub-spec.md) §4 (`Party-2`) & [`docs/handoff/party1.md`](party1.md)  
**Status:** Ready for Fable's mandatory critical security review before merge.

---

## 1. Deliverables Summary & File Ownership

Zero `Cargo.toml` / `Cargo.lock` / `flake.*` edits. Zero edits to `crates/sim`, `crates/audio`, `crates/relay`, `hud.rs`, `forge.rs`, `canvas.rs`, or `wardrobe.rs`.

| Component | Files | Responsibility |
| :--- | :--- | :--- |
| Browser Party JS Bridge | `crates/client/src/party.js`, `web/index.html` | Early `<head>` URL invite reader + `history.replaceState` secret scrubber, one-shot invite handoff closure, `sessionStorage` (`runebreak.party.v1`) helpers, `POST /api/parties` (`cache: 'no-store'`), and `visibilitychange` + `pagehide` + wall-clock `Date.now()` + inline Blob Web Worker hidden-tab heartbeat. |
| Client `PartySession` Driver | `crates/client/src/party.rs`, `crates/client/src/main.rs` | `PartyPlugin`, `ClientParty` (`PartyService`), `PartyRuntime` wrapping `net::PartySession<AnyTransport>`, `HttpPartyEndpoint`, credential codec (`format_party_record` / `parse_party_record`), boot auto-join/auto-rejoin, hidden-tab 5-minute idle disconnect & OS-frozen return guard, and unit tests. |
| Pure Party UI Model | `crates/ui/src/model/party.rs`, `crates/ui/src/model/mod.rs`, `crates/ui/src/ids/registry.rs`, `crates/ui/src/lib.rs`, `crates/ui/src/shell.rs`, `crates/ui/src/walk.rs` | Pure Bevy-free `PartyUiState` (credentials never enter `UiSnapshot`), 24 fixed + 2 indexed `QaId`s, `LoopbackParty` (`proto::PartyCore`-backed deterministic service for headless suites), `FollowPrompt` (`3-2-1` countdown), Quick Duel Relay upgrade for ≥2-member parties, and `Suite H` / Mobile `Suite G` coverage. |
| Runic Artifice Party Renderer | `crates/client/src/ui_view/party.rs`, `crates/client/src/ui_view/{mod,core,layout,view}.rs`, `crates/client/src/shell.rs` | Persistent Party Banner (Title/Lobby/Creative), Party Panel modal (`modal.party`), floating `3-2-1` Follow Banner (`panel.party.follow`), procedural 9×7 pixel leader crown, colored presence pills, monospace 13-char party codes (`Theme::mono_font`), `#p=` clipboard link expansion, and universal `.tip()` tooltips. |
| Automated Suites & 2-Seat E2E | `tests/ui/suite_h_party.json`, `tests/ui/mobile/suite_g_phone_play.json`, `scripts/party-e2e.mjs`, `scripts/ui-walk.mjs` | Headless + Desktop Chromium Suite H, Mobile `844×390` Suite G Party flows, and 2-seat real-relay Chromium E2E test (`--party`). |

---

## 2. Credential Storage Hygiene

- **Storage scope (`sessionStorage`, key `runebreak.party.v1`):**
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
  - Explicit `Leave`, `PartyEvent::Kicked`, and fatal refusals (`BadToken`, `BadRevivalProof`, `PartyNotFound`, `PartyClosed`, `PartyFull`) immediately call `web::storage_clear()` (`sessionStorage.removeItem('runebreak.party.v1')`).
  - On `PartyEvent::CodeRotated` (when another member is kicked), the updated `(new_code, token, new_secret)` is atomically overwritten in `sessionStorage`.
- **Zero credential leakage:**
  - `PartySecret` and `MemberToken` NEVER enter `UiSnapshot`, `UiNode`, `window.__runebreak_ui`, `window.__runebreak_party`, or `console.*` logs.
  - `POST /api/parties` uses `cache: 'no-store'` and never logs response bodies.
  - `scripts/party-e2e.mjs` intercepts every `console.{log,info,warn,error,debug}` call on both Chromium tabs and explicitly fails the suite if any `PartySecret` or `MemberToken` hex string appears in console logs, URL bar, or `window.__runebreak_party`.

---

## 3. Invite Links & Immediate URL-Bar Secret Scrubbing

- **Incoming invite links (both `?party=<code>&secret=<hex>` and `#p=<code>` / `?party=<code>`):**
  - An early inline `<script>` in `web/index.html` (`<head>`, running **before** WASM download or music prefetch) parses `party`/`p`/`secret` from both query and hash parameters.
  - Immediately calls `window.history.replaceState(null, '', cleanUrl)` to strip `party`, `p`, and `secret` while preserving unrelated query/hash params (e.g. `?party_idle_ms=...`, `?debug=gpu`). Because this executes before any subresource fetch or first paint, secrets never linger in browser history, `Referer` headers, or screenshots.
  - The parsed pair is held in a private closure (`window.__runebreak_take_party_invite`) that nulls its reference and deletes itself from `window` the instant WASM consumes it (`PartyRuntime::boot_auto_join`).
  - `crates/client/src/party.js` (`party_take_url_invite`) repeats the same `history.replaceState` scrub as defense in depth if `web/index.html` was bypassed.
  - If a user pastes a `?party=<code>&secret=<hex>` URL directly into `input.party.code`, `parse_party_invite_input` (`crates/ui/src/model/party.rs`) immediately strips the secret out of the visible text box (keeping only the 13-char code on screen) and verifies the secret with `verify_party_secret` before holding it transiently until `Join` or modal close.
- **Outgoing `Copy Invite Link` (`{origin}/#p=<13-char-code>`):**
  - Per `hub-spec.md` §4.3, `Copy Invite Link` copies `{origin}/#p=<13-char-code>` **without** `PartySecret`.
  - **Security rationale:** `PartyCore::hello` allows a holder of `PartySecret` to bypass `open: false` (for legitimate cold revival), so omitting `PartySecret` from shareable links guarantees that a leader toggling `Open to Invites = Off` blocks new joins and that secrets never enter chat logs, HTTP access logs, or browser history.

---

## 4. Mandatory 5-Minute Hidden-Tab Idle Disconnect & Silent Auto-Rejoin

- **Why Bevy `Update` / `setTimeout` alone is insufficient:** Browsers suspend `requestAnimationFrame` (freezing Bevy's `Update` schedule) and throttle main-thread timers in hidden/background tabs.
- **Architecture (`crates/client/src/party.js` + `crates/client/src/party.rs`):**
  1. `document.addEventListener('visibilitychange', ...)` fires immediately when `document.visibilityState` transitions to `'hidden'` or `'visible'`, passing wall-clock `Date.now()` directly into `PartyRuntime::on_hidden(now)` / `PartyRuntime::on_visible(now)`.
  2. When hidden with an active party session, `party.js` spawns a lightweight inline Blob **Web Worker** heartbeat (`startHiddenHeartbeat()`, with a `setInterval` fallback under strict CSP) that invokes `PartyRuntime::pump(Date.now())` every `1.5 s` independently of `requestAnimationFrame`.
  3. Each tick computes wall-clock elapsed time (`Date.now() - hidden_since_ms`) — keeping the WebSocket alive with keepalive Ping/Pong for the first `4m 59s`, and at `>= 300_000 ms` (`DEFAULT_HIDDEN_IDLE_MS`) `PartySession::pump` closes the WebSocket cleanly, transitions to `PartySessionState::IdleHidden`, and returns `stop_worker = true` so `party.js` terminates the Web Worker and revokes its Blob URL immediately.
  4. **OS-frozen mobile tab guard:** If a mobile OS suspends even Web Workers past 5 minutes, `PartyRuntime::on_visible(now)` checks `now.saturating_sub(since) >= idle_limit` first, drives `s.pump(now)` to tear down any stale OS socket cleanly into `IdleHidden`, and immediately calls `s.on_visible(now)` to silently auto-rejoin (or cold-revive if the party idled out on the relay) preserving `MemberId`.
  5. **`pagehide` handler:** Closes the socket cleanly on tab navigation/close while keeping `sessionStorage` intact so a reload silently rejoins.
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

All builds, CI, Desktop/Mobile Chromium walks, and 2-seat real-relay E2E ran on an ephemeral Fly Sprite (`nix develop`, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `RUNEBREAK_NO_AUDIO=1`), torn down immediately after completion.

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
   - Seat 1 creates party (`POST /api/parties` + `/ws/party?party=...`), `sessionStorage['runebreak.party.v1']` verified (`code`, 32-hex `token`, 32-hex `secret`, `origin`).
   - Seat 2 navigates to `?party=<code>&secret=<hex>&party_idle_ms=1500` → **`history.replaceState` strips `party` & `secret` immediately while preserving `?party_idle_ms=1500`**; auto-joins via `fly-replay` (`m-b -> m-a`); both tabs report `member_count === 2`.
   - Presence sync verified live (`In Hub` ↔ `Crafting` ↔ `In Lobby`).
   - Hidden-tab Web Worker idle disconnect verified (`visibilitychange -> hidden` → `state === 'idle_hidden'`, `idle_disconnects >= 1`, `worker_active === false`, Seat 1 sees `[Away]`); `visibilitychange -> visible` → silent auto-rejoin (`state === 'connected'`, `rejoins >= 1`, Seat 1 sees `[In Hub]`).
   - Launch Match Together verified: Seat 1 Quick Duel creates Relay room, Seat 2 receives `3-2-1` Follow Banner (`panel.party.follow`), clicks `Join Now`, both land in the exact same Relay lobby, and both return to Title with the Party 100% intact.
   - Leader Kick verified: party code rotates cleanly (`old -> new` on relay), kicked Seat 2 returns to solo with `sessionStorage['runebreak.party.v1'] === null`.
   - Security hygiene audit: **0 secrets or tokens** in console logs, URL bar, or `window.__runebreak_party`; **0 console errors**.
5. **Visual Inspection:** Pulled Desktop (`1280×720`), Mobile (`844×390`), and 2-seat E2E screenshots (`modal.party` solo/invite/2-seat/rotated, persistent Party Banner, `3-2-1` Follow Banner, Lobby together) and inspected every screenshot visually. Caught and fixed a tofu glyph (`★`) in Lobby's plain-text `list.party.members` summary (replaced with plain ASCII `[Leader]`), re-verified cleanly.

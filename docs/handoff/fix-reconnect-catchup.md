# Fix-ReconnectCatchup Handoff

**Branch:** `fix-reconnect-catchup` (merged onto `main` `0d1d065`)
**Scope:** Mid-match reconnect catch-up, duplicate-tab rejoin storm halt, and glyph fallback fixes (`crates/client/src/{game,play,ui_view/{theme,view}}.rs`, `crates/net/src/session.rs`, `crates/ui/src/{lib,model/{hud,mod}}.rs`). Zero edits to `Cargo.*`, `flake.*`, `crates/sim`, `crates/proto`, or `crates/relay`.

---

## 1. Root Causes & Fixes

### 1.1 Fast Mid-Match Reconnect Catch-Up & Input/UI Suppression
- **Client catch-up loop (`crates/client/src/play.rs`, `crates/client/src/game.rs`):**
  - Raised burst catch-up budget to `MAX_CATCHUP_TICKS = 128` within a `12 ms` monotonic `Instant` slice per frame (`CATCHUP_SLICE_MS = 12`), skipping intermediate VFX/audio record buffering, world-texture syncs, danger probes, and per-tick `sim.artificers()` snapshots on quiet replayed ticks (`!catching_up || !ev.is_empty() || m.artificer_hp.is_empty()`).
  - Exposed `Net::catching_up(&self) -> bool` (and `"catching_up"` in `play::state()`), forced `human_turn() == false`, suppressed `aim` and `callout` in `Net::facts`, and cleared stale callouts while behind live.
- **HUD & View (`crates/ui/src/model/hud.rs`, `crates/ui/src/model/mod.rs`, `crates/client/src/ui_view/view.rs`):**
  - Added `HudFacts::catching_up`: suppresses `"Your Turn"` banner/callout, disables spell/Swift/Pass buttons and world-canvas clicks, hides the turn timer in `hud_top_pill`, and displays `"Catching up..."` (turn banner) and `"Syncing..."` (transport badge) until caught up to live.

### 1.2 Duplicate-Tab Seat-Token Rejoin Storm Halt
- **Session (`crates/net/src/session.rs`):**
  - Added `Failure::ReplacedInAnotherTab`: tracks rapid post-`Welcome` drops (`< 3 s`) and halts auto-reconnect after 3 rapid drops instead of infinitely ping-ponging a seat token between two open tabs. Stable welcomes reset the counter and backoff.
- **Client & UI (`crates/client/src/play.rs`, `crates/ui/src/lib.rs`, `crates/ui/src/model/mod.rs`):**
  - On `Failure::ReplacedInAnotherTab`, closes the displaced room via `close_room_keeping_storage()` (preserving the surviving tab's `localStorage` seat token), dispatches `UiAction::RoomReplacedInAnotherTab`, returns to `screen.title`, and surfaces `"Room is open in another tab"` via `toast.lobby.host_left`.

### 1.3 Glyph Fallbacks
- **Text inputs (`crates/client/src/ui_view/view.rs`):** Replaced `U+2026` (`…`) in scrolled text inputs with pure ASCII `"..."` to avoid tofu boxes in `FiraMono`-subset / `PixelifySans`.
- **HUD Ultimate dock (`crates/client/src/ui_view/theme.rs`, `crates/ui/src/model/hud.rs`):** Replaced the hollow 8-spoked `rune_apex` icon with a crisp 7×7 5-point pixel star and removed the raw `'★'` prefix from `btn.hud.spell.5` / `btn.hud.spell.6` labels.

---

## 2. Permanent Automated Tests Added

- `crates/net/src/session.rs`:
  - `session::tests::duplicate_tab_same_token_halts_reconnect_storm_cleanly`
  - `session::tests::stable_welcome_resets_rapid_drop_counter_and_backoff`
- `crates/ui/src/model/hud.rs`:
  - `model::hud::tests::catching_up_suppresses_your_turn_callout_and_input_and_restores_live`
  - `model::hud::tests::room_replaced_in_another_tab_returns_to_title_with_toast`
- `crates/client/src/play.rs`:
  - `play::tests::reconnect_catchup_burst_steps_and_suppresses_your_turn_and_vfx`
  - `play::tests::duplicate_tab_replaced_event_surfaces_another_tab_toast_on_title`

---

## 3. Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`, run on a Fly Sprite with `CI_JOBS=4`, `ARTIFICERS_NO_AUDIO=1`, `CARGO_PROFILE_DEV_DEBUG=0`).

- `scripts/ci.sh` → **`=== ci: all green`**
  - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/license-audit.sh --check`, `scripts/check-wasm-bindgen.sh`
  - `cargo clippy --workspace --all-targets -- -D warnings`, `harness` + `net --all-features`, `net --target wasm32-unknown-unknown`
  - Headless nextest: `608 passed, 6 skipped` (`sim..audio`) + `42 passed, 1 skipped` (`net --features wss`) + `3 passed, 0 skipped` (`harness join_e2e`)
  - Native client nextest: `110 passed, 0 skipped`
  - `trunk build`, `scripts/p2p-proof.sh` (`p2p-proof: all green`), INV-2 native vs `wasm32-wasip1` (seeds 1, 7, 42 + 3 golden replays identical)
- `node scripts/ui-walk.mjs` (`1280x720`) → **9/9 suites + Music-1 + Keys-1 + P0B Trial Lab PASSED**; UI-2 `448/448 visible (100%)`, `339/339 activated (100%)`, `29 exempt`; UI-8 `0` layout findings; UI-10 `0` console errors.
- `node scripts/ui-walk.mjs --mobile --size 844x390` → **Suite G (462 steps) + Music-1 + Mobile DOM & Multi-Touch Real Checks PASSED**; UI-2 `272/272 visible (100%)`, `174/174 activated (100%)`, `19 exempt`; UI-8 `0` layout findings; UI-10 `0` console errors.
- `node scripts/ui-walk.mjs --e2e` → **PASS** (`same outcome and final confirmed turn hash after WS drop + 60s away + context-lost reload; console errors 0`; both peers converged at `tick 4221`, `hash eb0cfa3432d6bea4`, `26` hashes).
- Local `scripts/license-audit.sh --check` → **ALL CHECKS PASSED**.

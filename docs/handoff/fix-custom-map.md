# Fix-CustomMap Handoff (`HJ-1` P0 + `Q5-4` P1)

Branch: `fix-custom-map` (off `main` at `13f3088`).
Wire & determinism impact: **`PROTO_VERSION = 4` unchanged**, **`SIM_VERSION` unchanged**, **zero `Cargo.*` edits**, **zero `proto` / `sim` / `net` changes**.

## Root Cause Analysis

### 1. `HJ-1` (P0 — Custom Maps Silently Fell Back to `The Drowned Apothecary` Locally and Online)
1. **Unimplemented custom level upload in `crates/client/src/play.rs`:** `Net::op(&LobbyOp::SetLevel(doc_hash))` only searched the static `level_table()` of built-in starter arenas (`content::builtin::levels()`). Selecting any saved custom map returned `None`, logged `"custom levels are not uploaded yet (backlog)"`, and returned early without calling `Session::set_level(...)`. The room remained on `level_table().first()` (`The Drowned Apothecary`) while `UiModel` updated `RoomState::map_name` locally, misleading the host while guests and `Sim::new` loaded `The Drowned Apothecary`.
2. **Missing blob transfer from `UiModel` to `RoomService`:** `HeadlessShell::run` forwarded only `LobbyOp::SetLevel(doc_hash)` to `RoomService::lobby(&op)`, without passing the custom map's canonical `content::LevelBlob` bytes.
3. **Validator parity gap (`LevelDoc::validate` vs `content::LevelData::validate`):** World Canvas validated only a 1 px cell below each spawn (`y + 1`) and counted all non-Air cells toward terrain density, whereas `content::resolve` validates an 8 px safe solid/powder footing strip (`FOOTING_W = 8`, excluding `HAZARD | EXPLOSIVE`), exact 16×22 grid-bounded Air headroom, and solid/powder-only density (`12–72%`). Additionally, `Factory::check_level` only checked `LevelData::from_blob(bytes).is_ok()` without validating materials or CD §4.2 rules before `BlobOk`.
4. **Saved custom map name & guest lobby display:** `canvas_save` renamed `"Untitled Map"` to `"Custom Map N"` in memory but serialized the unnamed copy to storage; `UiModel::room_joined` displayed `"—"` when joining a room with an already-selected custom map, and remote guests never received the decoded `LevelData.meta.title` from the arrived `LevelBlob`.

### 2. `Q5-4` (P1 — World Canvas 1 px Spawn Pedestal Sweet Spot)
- `CanvasTool::Spawn` placed pedestals at raw click `(x, y)`, requiring exact pixel-hunting to satisfy `safe_footing` directly on row `y + 1`.

## Changes Made (Surgical Scope)

- **`crates/ui/src/docs.rs` & `crates/ui/src/catalog.rs`:**
  - Added canonical conversions `LevelDoc::to_level_data`, `LevelDoc::from_level_data`, `LevelDoc::to_level_blob`, `gravity_preset`, and `wind_preset`.
  - Added `LevelDoc::validate_tables` and `density_pct_tables` backed by `content::LevelData::validate`, plus reusable `is_safe_footing_cell`, `has_safe_footing`, and `has_clear_headroom` helpers.
  - Updated `LevelDoc::starter` to build an 8 px wide stone footing pedestal under each spawn, and tagged `Catalog::stub()` `Gunpowder` (`EXPLOSIVE`) and `Lava`/`Acid`/`Fire` (`HAZARD`) to match real content rules.
- **`crates/ui/src/model/canvas.rs`:**
  - Switched World Canvas validator & density readout to `validate_tables` / `density_pct_tables` so every saved custom map is guaranteed accepted by `Factory::check_level` and `content::resolve`.
  - Fixed `canvas_save` to persist the assigned `"Custom Map N"` title, sync `c.doc.name`, and record `preferred_map = Some(slot)`.
  - Accepted both `bsl1.` and canonical `arl1.` share codes in `canvas_import`.
  - Implemented `Q5-4` vertical surface snapping (`snap_spawn_y`: scans up to 24 canvas px downward through air or 20 canvas px upward out of terrain onto safe footing + clear headroom, while keeping far mid-air clicks unsnapped and preventing duplicate stacked pedestals).
- **`crates/ui/src/lib.rs`, `crates/ui/src/model/mod.rs`, `crates/ui/src/model/lobby.rs`, `crates/ui/src/shell.rs`:**
  - Added `RoomService::register_level(doc_hash, blob)` invoked by `HeadlessShell::run` before `LobbyOp::SetLevel(doc_hash)`.
  - Added `UiAction::LevelName { hash, name }` so guests display the host's decoded custom map title in `select.lobby.map` once the blob arrives.
  - Auto-equipped `preferred_map` when hosting a new Local/Relay/P2P room, and propagated map `gravity`/`wind` presets into `MatchConfig` when selecting or auto-equipping a map.
- **`crates/client/src/play.rs`:**
  - Cached custom level blobs (`MAX_CUSTOM_LEVELS = 16`) in `ClientRooms` and `Net` (preserving custom maps across local `Rematch` rebuilds), wired `Net::op(&LobbyOp::SetLevel)` to upload custom `LevelBlob`s via existing `Session::set_level` (`proto` `ClientMsg::Blob` chunking, `PROTO_VERSION = 4` unchanged), and translated custom `blob_hash ↔ doc_hash` in `lobby_for_model`.
  - Hardened `Factory::check_level` to verify `BlobHash::of(bytes) == hash`, `LevelData::from_blob`, material table bounds, and `level.validate(&self.tables).ok()`.
  - Announced decoded remote custom level titles via `UiAction::LevelName` once `Session::blobs()` receives the level blob.
  - Added additive diagnostic fields (`level_hash`, `level_title`, `state_hash`) to `Net::state_json` (`window.__artificers_game.state()`).
- **Permanent Regression Tests (Rule 13):**
  - `crates/ui/src/docs.rs`: `level_doc_converts_to_canonical_level_blob_and_validates`.
  - `crates/ui/src/model/canvas.rs`: `spawn_pedestal_snaps_vertically_to_surface_and_preserves_midair`.
  - `crates/client/src/play.rs`: `custom_world_canvas_map_loads_in_local_quick_duel_and_rematch`.
  - `crates/client/src/relay_e2e.rs`: `two_clients_load_and_play_custom_world_canvas_map_over_relay`.
  - `tests/ui/real/suite_d_custom_map.json`: real-input browser walk creating a custom arena with snapped spawns, auto-equipping in Quick Duel, starting the real lockstep sim, casting, and forfeiting cleanly.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (inside flake `nix develop`).

1. **Full `scripts/ci.sh`:** exit 0 (`=== ci: all green`):
   - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh`: pass.
   - `cargo clippy --workspace --all-targets -- -D warnings` + `net` wasm32 clippy: 0 warnings.
   - Headless nextest: `507/507` passed, `net --features wss`: `40/40` passed, `harness::join_e2e`: `3/3` passed.
   - Native `client` nextest: `91/91` passed (including `custom_world_canvas_map_loads_in_local_quick_duel_and_rematch` and `two_clients_load_and_play_custom_world_canvas_map_over_relay`).
   - `trunk build`: pass.
   - `scripts/p2p-proof.sh`: `p2p-proof: all green` (20 turns identical hash trail, 0 console errors).
   - `INV-2` native vs `wasm32-wasip1`: seeds 1/7/42 + all 3 golden replays identical.
2. **Desktop Browser UI Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
   - `8/8` suites passed (Suites A–F + `tests/ui/real/suite_d_custom_map.json` + `tests/ui/real/suite_f_real_match.json` + Music-1 + Keys-1).
   - UI-2 coverage: `393/393` visible (100%), `288/288` actionable (100%); UI-8 layout findings: `0`; UI-10 console errors: `0`.
3. **Mobile Browser UI Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`):**
   - Suite G (`455` steps) + Music-1 + Mobile DOM/Multi-Touch checks passed.
   - UI-2 coverage: `272/272` visible (100%), `174/174` actionable (100%); UI-8 layout findings: `0`; UI-10 console errors: `0`.
4. **Relay Browser Walk (`node scripts/ui-walk.mjs --relay`, `1280×720`):**
   - `Suite B (real relay)` passed (`78` steps, `0` layout findings, `0` console errors).
5. **2-Seat Online Relay + Local Quick Duel Custom Map Browser Gate (`1280×720`, visually inspected):**
   - World Canvas: off-surface spawn clicks (`y=211`, `y=231`) snapped cleanly onto Stone floor (`Validator: pass`).
   - Local Quick Duel: auto-equipped `Custom 1: Custom Map 1`, booted custom Stone + central Wood tower + twin Gunpowder Kegs arena (`level_title: "Custom Map 1"`, `level_hash: "9c505ddde18b186b9a633a0185dd3315"`).
   - 2-Seat Relay (`Alice` + fresh `Bob` with 0 local maps): Bob's Lobby displayed `Custom Map 1`; both seats rendered identical custom arena with matching `level_hash`, matching tick-60 `state_hash` (`4e34fb743ba2f7e9`), matching Turn 1 confirmed hash (`cbdf899586ce8f73`), and `0` console errors.

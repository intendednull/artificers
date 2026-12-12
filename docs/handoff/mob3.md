# Handoff: Mob-3 — Lifecycle & Mobile Perf (branch `mob3`)

Author: Mob-3 implementer (Gemini 4 Neon), 2026-12-12.
Base: `main` (`13af5c6`).
Scope: Mobile Landscape Play-First track **Mob-3** (`docs/handoff/mobile-spec.md` §7.2, §7.3, §7.5, §7.6): away-grace & active-turn forfeit policy, client reconnect & visibility wakeup, WebGL context-loss recovery overlay, screen wake lock, `?perf=1` readout, auto quality tier, compact backing-store DPR cap, release WASM brotli size budget, `ui_picking` experiment, and `twiggy top` breakdown.

No `SIM_VERSION`, `PROTO_VERSION` (3), or `HANDOFF_VERSION` (1) changes. No `Cargo.toml`, `Cargo.lock`, or `flake.lock` changes. No Mob-1 or Mob-2 files touched.

## Commits on `mob3`

1. **`1bdacb1`** — `proto/net/relay: away_grace_ms policy, active forfeit, 130s relay give_up & on_visible`
   - `crates/proto/src/room.rs`: `leave_grace_ms` (10 s) still closes silent sockets and makes their seats ownerless; ownerless seats are logged `Ctl::SeatLeft` only after `away_grace_ms` (120 s on `RoomKind::Relay`, 10 s on `RoomKind::P2pHost` where links cannot reconnect). An ownerless **active** seat gone `>= leave_grace_ms` logs `Ctl::Forfeit(seat)` for that turn (a seat already away when its turn starts forfeits on the next room tick). Returning within `away_grace_ms` resumes seamlessly. H1 handoff `export`/`import` carries away state without bumping `HANDOFF_VERSION`.
   - `crates/net/src/session.rs`: raised `SessionConfig::new(TransportKind::Relay)` `give_up_ms` from 30 s to 130 s (P2P/Local unchanged at 30 s); added `Session::on_visible(now)` to reset reconnect backoff and retry at once (or ping if connected; no-op on P2P/Local).
   - `crates/relay/src/rooms.rs`: raised `ROOM_IDLE_TTL_MS` from 120 s to 150 s so an all-away room survives the 120 s away grace.
   - `crates/proto/tests/netcode.rs` & `crates/net/tests/session.rs`: added unit/integration coverage for every grace case, active-turn forfeit, return-within-120 s resume, P2P 10 s leave grace, H1 handoff, `on_visible` backoff reset, and a 60 s away-then-resume convergence match.
2. **`1554a7a`** — `client: lifecycle plugin, context-lost overlay, wake lock, perf readout & DPR cap`
   - `crates/client/src/lifecycle.js` & `crates/client/src/lifecycle.rs` (dumb DOM executors, zero game state in JS):
     - **WebGL context loss:** `webglcontextlost` on `#brimstroke` presents DOM overlay `data-qa="overlay.shell.context_lost"` with single reload button `data-qa="btn.shell.context_lost.reload"`. On relay rooms with a stored CLIP token (`brimstroke.seat.v1`), shows `RELAY SEAT SAVED` badge and `Reload & Rejoin`; on local/P2P matches, warns `"Local and P2P matches do not survive a reload."`.
     - **Visibility wakeup:** on `visibilitychange -> visible`, auto-reloads when WebGL context is already lost at most once per 30 s (`sessionStorage` key `brimstroke.ctx_reload_at.v1`), re-requests wake lock if wanted, and calls `play::on_page_visible()` to retry relay sessions immediately with reset backoff.
     - **Screen wake lock:** `navigator.wakeLock.request('screen')` while in `screen.lobby_room` or `screen.match_hud`; re-requested on `visible`; released on leaving; feature-detected with silent failure.
     - **`?perf=1` readout:** renders `data-qa="overlay.shell.perf"` (top-right, below `Pause`) showing `fps`, `frame CPU ms`, `max tick ms`, `wasm memory bytes`, `light` tier/source, and effective DPR + backing-store size. Also exposes `window.__brimstroke_perf` and `window.__brimstroke_lifecycle`.
     - **Auto quality tier (`AutoQuality`):** starts at full quality (`light=1`); after a 0.5 s warm-up, averages frame time over the opening 3.0 s of a match (min 8 frames, `dt` clamped `<= 250 ms`). If average > 20 ms, switches `cfg.fx.light = false` at runtime and persists `{"light":false}` in `localStorage` (`brimstroke.quality.v1`). `?fx=` and `?light=` URL params always override.
     - **Backing-store DPR cap:** `lifecycle_apply_dpr_cap` caps `window.devicePixelRatio`, `#brimstroke` `ResizeObserverEntry.devicePixelContentBoxSize`, and `matchMedia` resolution checks at `2.0` on compact/phone viewports (`?dpr=` overrides) *before* `WinitPlugin` initializes so backing store, logical layout, and pointer/touch coordinates remain 1:1 aligned.
     - **Mob-2 coordination surface:** exports `lifecycle::P2P_MOBILE_WARNING` and `lifecycle::p2p_compact_warning(layout)` so Mob-2 can display or gate compact-layout "Host P2P" messaging without touching Mob-3 files.
   - `crates/client/src/post.rs`: dynamically syncs `PostParams` feature bits and toggles `Camera.is_active` on `EMIT_LAYER`/`BLUR_H_LAYER`/`BLUR_V_LAYER` when `cfg.fx.light` flips at runtime.
   - `crates/client/src/play.rs`, `seat_storage.rs`, `config.rs`: added `SessionLifecycle`, `on_page_visible()`, per-tick sim timing (`max_tick_ns` around `ls.advance`/`push_local`), `has_stored_seat()`, and `?perf=1` / `?dpr=` / stored quality loading.
3. **`a34e891`** — `e2e: add 60s hidden-tab away-grace and WebGL context-loss reload checks to relay-e2e`
   - `scripts/relay-e2e.mjs`: added a 60 s hidden-tab simulation (guest socket closed + WebSocket reconnects blocked while host advances through forfeited turns and guest holds its seat past 30 s, then resumes immediately on `visibilitychange -> visible`), followed by mid-match `WEBGL_lose_context.loseContext()`, verifying `data-qa="overlay.shell.context_lost"`, real CDP click on `Reload & Rejoin`, automatic CLIP seat rejoin, and identical final outcome + turn hash.
4. **`6eea855`** — `perf/ci: add brotli WASM size budget (5,000,000 B) to CI & stage-deploy`
   - `scripts/check-wasm-size.sh`: enforces the brotli-compressed release WASM budget (`WASM_BR_BUDGET_BYTES`, default `5,000,000` B / `4.77 MiB`, ~208 KB headroom over the measured `4,792,254` B / `4.57 MiB` build; within tech §2.9 `<= 5 MB`).
   - Wired into `scripts/ci.sh` (under `CI_WEB_RELEASE`) and `scripts/stage-deploy.sh`.

## Perf & Size Measurements (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

### `?perf=1` Readout (Desktop & Mobile Emulation)

Measured in headless Chromium (`Google Chrome 150.0.7871.124`, ANGLE SwiftShader software WebGL2) on `drowned_apothecary`:

| Profile | Viewport / Native DPR | Effective DPR / Backing Store | FPS | Frame dt (ms) | Frame CPU (ms) | Max Tick (ms) | WASM Memory | Quality |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| Desktop (`?perf=1`) | `1280×720`, DPR 1 | `1.00` (`1280×720`) | 11.7 | 85.47 | 11.83 | 0.50 | 53,215,232 B (50.8 MiB) | `light=1` |
| Mobile 4× CPU **before cap** (`?perf=1&dpr=3&light=1`) | `844×390`, DPR 3 | `3.00` (`2532×1170`) | 6.0 | 167.45 | 34.30 | 3.50 | 62,980,096 B (60.1 MiB) | `light=1` (`url`) |
| Mobile 4× CPU **capped + auto quality** (`?perf=1`) | `844×390`, DPR 3 | `2.00` (`1688×780`) | 7.3–9.8 | 137.80 | 32.80 | 2.70 | 60,555,264 B (57.8 MiB) | `light=0` (`auto`, persisted) |

Real-phone measurements (iPhone Safari / Android Chrome) are pending hardware access per §7.6 item 4; `?perf=1` is ready for operator reporting.

### Release WASM Size & `ui_picking` Experiment

Built with `trunk build --release --cargo-profile web` (`opt-level = "z"`, fat LTO, `strip = true`, `wasm-opt 129 -Oz`, `brotli -q 11`):

| Build | Raw `.wasm` | Brotli `.wasm.br` | Delta vs Baseline | Browser Walk Result |
| :--- | ---: | ---: | :--- | :--- |
| **Baseline (with `ui_picking`, kept)** | `27,127,948 B` (`25.87 MiB`) | `4,792,254 B` (`4.57 MiB`) | — (`207,746 B` under 5 MB budget) | **PASS** — Suites A–F + Real F 7/7, 337/337 ids, 0 layout findings, 0 console errors; `--p2p` PASS |
| **Without `ui_picking` (reverted)** | `25,491,438 B` (`24.31 MiB`) | `4,503,194 B` (`4.29 MiB`) | `-1,636,510 B` raw / `-289,060 B` (`-6.03%`) brotli | **FAIL in release `web` profile** — panics at boot in `parley-0.11.1/src/shape/mod.rs:94:22` (`index out of bounds: the len is 1 but the index is 0`) |

**Why `ui_picking` was kept:** Removing `"ui_picking"` compiled cleanly and passed all native tests plus dev-profile `trunk build` walkers (337/337 ids, `--relay`, `--e2e`), saving `289,060 B` (`-6.03%`) brotli. However, testing the **release `web` profile** WASM in Chromium hit an immediate startup panic inside `parley-0.11.1/src/shape/mod.rs:94` (`&styles[initial_style_index as usize]` reporting `the len is 1 but the index is 0` — an impossible bounds failure in sound Rust, pointing to a `rustc 1.97.1` fat-LTO or `wasm-opt 129 -Oz` miscompilation triggered by the changed link graph). Per §7.6 / PM brief ("only keep it if everything still passes"), `ui_picking` was retained and `Cargo.toml`/`Cargo.lock` remain untouched relative to `main`. Recommend Fable investigate `wasm-opt` flags / `parley` LTO codegen before retrying `ui_picking` removal.

### `twiggy top` Summary

On the stripped release artifact (`client-67a2189b70402978_bg.wasm`, `27,127,948 B`, `78,056` rows):
- Largest stripped items: `data[4887]` (`286,529 B`, 1.06%), `data[0]` (`211,208 B`, 0.78%), `elem[0]` (`201,535 B`, 0.74%), `code[2590]` (`154,886 B`, 0.57%), `code[4]` (`121,469 B`, 0.45%), `code[0]` (`108,523 B`, 0.40%).

Symbolized crate breakdown from `twiggy top` on the unstripped `wasm32-unknown-unknown/debug/client.wasm` (excluding `.debug_*` / `"function names"` sections; `53.89 MiB` non-debug code + data):

| Crate / Bucket | Shallow Size | Share |
| :--- | ---: | ---: |
| `bevy_ecs` | `12,006.5 KiB` | `21.76%` |
| `[data/rodata]` | `8,135.8 KiB` | `14.74%` |
| `core` | `5,235.9 KiB` | `9.49%` |
| `hashbrown` | `2,909.5 KiB` | `5.27%` |
| `bevy_reflect` | `2,648.0 KiB` | `4.80%` |
| `alloc` | `2,024.3 KiB` | `3.67%` |
| `ron` | `1,843.9 KiB` | `3.34%` |
| `bevy_asset` | `1,660.3 KiB` | `3.01%` |
| `naga` | `977.8 KiB` | `1.77%` |
| `bevy_color` | `971.7 KiB` | `1.76%` |
| `bevy_render` | `837.7 KiB` | `1.52%` |
| `wgpu_core` | `797.7 KiB` | `1.45%` |
| `bevy_ui` | `785.8 KiB` | `1.42%` |
| `bevy_input` | `655.2 KiB` | `1.19%` |
| `client` | `504.7 KiB` | `0.91%` |
| `glam` | `493.2 KiB` | `0.89%` |
| `wgsl_parse` | `472.2 KiB` | `0.86%` |
| `bevy_picking` | `454.7 KiB` | `0.82%` |
| `bevy_sprite_render` | `423.2 KiB` | `0.77%` |
| `bevy_camera` / `content` / `read_fonts` / `skrifa` / `bevy_text` | `358–385 KiB` each | `0.65–0.70%` |

## Verification (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All final verification on `6eea855` passed cleanly (heavy runs offloaded via `fdx` to an ephemeral 8-vCPU Nix host after operator gaming notice; host destroyed via `fdx down mob3`):

1. **Full CI (`scripts/ci.sh`):** `=== ci: all green` (exit 0) — `fmt`, `check-deps` (10 crates), `check-wasm-bindgen` (`0.2.126`, `wasm-opt 129`), workspace + `--all-features` + wasm32 `net` clippy (`-D warnings`), 332/332 headless nextest + doctests, `net --features wss`, `harness --features online` (`join_e2e` 3/3), native `client` nextest (including `lifecycle::tests::*`), `trunk build`, `p2p-proof: all green` (19.1 s, 0 console errors), INV-2 native vs `wasm32-wasip1` (`wasmtime`) seeds 1/7/42 + all 3 golden replays identical.
2. **Browser UI walk A–F + Real F (`node scripts/ui-walk.mjs`, tested on release `web` profile wasm):**
   - 7/7 suites passed (`Suite A` 29.1 s, `Suite B` 141.2 s, `Suite C` 103.3 s, `Suite D` 71.3 s, `Suite E` 63.3 s, `Suite F` 42.4 s, `Suite F (real)` 23.8 s).
   - `UI-2 coverage (browser, real input): visible 337/337 registered ids (100%), activated 236/236 actionable (100%), 29 exempt`.
   - `UI-8 layout findings at 1280x720: 0`, `UI-10 console errors: 0`.
3. **Real-relay Suite B (`node scripts/ui-walk.mjs --relay`):**
   - `pass Suite B (real relay): Relay Lobby, Seats & Match over scripts/relay-local.sh (78 steps, 38.4s)`, `UI-8 layout findings at 1280x720: 0`, `UI-10 console errors: 0`.
4. **Extended Relay E2E (`node scripts/ui-walk.mjs --e2e`):**
   - WS drop at turn 2 → reconnected cleanly.
   - 60 s simulated hidden guest tab → host advanced turns 2 → 17 via forfeits while guest kept its seat past 30 s, resumed in 10.5 s on `visibilitychange -> visible`, and played turn 18.
   - Mid-match `WEBGL_lose_context.loseContext()` at turn 18 → `overlay.shell.context_lost` visible with `Reload & Rejoin` → real CDP click → CLIP `brimstroke.seat.v1` auto-rejoin via `fly-replay` → caught up in 28.6 s → finished with identical outcome `{"win":0}` and final turn hash `cfbf7feda7dbb9bf` (20 hashes, tick 3334), both cleared `brimstroke.seat.v1`, `console errors 0`.
5. **P2P E2E (`node scripts/ui-walk.mjs --p2p`, tested on release `web` profile wasm):**
   - `p2p-e2e: PASS: match identical (26 turns, hash 08160f2cd001c12a), HostLeft toast in 343 ms, console errors 0`.
6. **Staged Release Build & Smoke (`scripts/stage-deploy.sh`):**
   - Staged static-pie musl `relay` (`2.3M`) + release `client-67a2189b70402978_bg.wasm` (`25.87 MiB` raw, `4.57 MiB` brotli).
   - `scripts/check-wasm-size.sh`: `ok (207746 bytes headroom)` against `5,000,000 B` budget.
   - Smoke checks against the staged static musl `relay` serving the staged brotli `dist/`: `GET /healthz` 200, `GET /*.wasm` `application/wasm` + `content-encoding: br` + `cache-control: public, max-age=31536000, immutable`, exact brotli (`4792254 B`) and identity (`27127948 B`) byte counts, and `relay::e2e external_relay_two_players_converge` PASS (`15 turns, outcome Some(Draw), 16 trail hashes agree`).
   - Note: `docker build` inside `stage-deploy.sh --smoke` requires `DOCKER_CONTEXT=rootless` on rootless Docker hosts and was not run locally after the operator gaming notice (the `fdx` Nix host had no Docker daemon installed).

## Creative Lead Visual Review (Neon)

- Reviewed 4 screenshots under `tests/out/mob3/` (`01-perf-desktop-1280x720.png`, `02-perf-mobile-844x390.png`, `03-context-lost-local.png`, `04a-context-lost-relay.png`).
- **Verdict:** **STRONG VISUAL GO**, zero must-fixes.

## Notes & Coordination

- **Mob-2 ("Host P2P" on compact layout):** `crates/client/src/lifecycle.rs` exposes `P2P_MOBILE_WARNING` (`"Hosting a P2P match on a phone requires keeping this tab open — backgrounding ends the room."`) and `p2p_compact_warning(layout: LayoutMode) -> Option<&'static str>`. Mob-2 can wire this warning text into the create-room / P2P host UI in compact layout without touching Mob-3 files.
- **Follow-up for Fable:** Investigate why dropping Bevy `ui_picking` triggers a release-only `parley-0.11.1/src/shape/mod.rs:94` bounds panic under `profile.web` (`opt-level = "z"`, fat LTO, `wasm-opt 129 -Oz`); resolving it unlocks a ~282 KiB (`-6.03%`) brotli reduction.

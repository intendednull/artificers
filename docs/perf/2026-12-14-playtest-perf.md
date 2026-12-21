# Playtest perf pass (2026-12-14)

> Historical record. Preview hostnames use reserved example domains.

Owner: perf engineer (Opus 5.5), for the concierge and operator. Trigger: friends' playtest, "seems
like we have some performance issues". No symptoms came with it, so this pass starts from the
cycle-2 QA profiles (`QA-Perf-Wasm`, `QA-WasmMemory-DeepDive`) and a fresh code review.

All numbers are headless Chromium on a Fly Sprite (8 shared vCPU, SwiftShader WebGL2), baseline and
fix built from the same commit base and measured back to back on the same host. SwiftShader makes
absolute frame times pessimistic; read the **deltas**. `rustc 1.97.1` (flake).

## 1. What was fixed and what it measured

Each fix is its own branch on `main` (d802aa6), gated on a Sprite with `scripts/ci.sh` (full),
`node scripts/ui-walk.mjs` and `node scripts/ui-walk.mjs --mobile`. Numbers come from
`scripts/perf-chaos.mjs` (the QA deep profiler, extended with draw counts, chaos frame
percentiles, a mid-blast screenshot and the inspector report). Each run: Quick Duel, cast, exit,
then Trial Lab Hellfire Deluge + Powder Keg Barrage + both again. Each build is served from its
own `dist/` on the same Sprite.

| Branch | Fix | Before (main) | After | Passes |
| :--- | :--- | ---: | ---: | :---: |
| `fix-wasm-memory` | Juice particles, shockwave rings, core flashes, scorches and the aim arc drawn as one batched `Mesh2d` per layer (shared material, vertex colours) instead of ~2,800 pooled sprites. Also change-guarded sprite writes and the YOU-marker text re-layout. | WASM heap peak 86.9–88.3 MiB | **58.0–60.1 MiB** (`?juice=0` floor 50.2) | 4 + 4 |
| | | 144-byte uniform uploads 70k–112k per run | **368–516** | |
| | | Draw calls per chaos frame p50 505–1086, max ~1,750 | **43** | |
| | | Frame CPU in chaos p50 22–36 ms, p95 52–55 ms | **8.3–9.3 ms, 16–20 ms** | |
| `fix-perf-cache` | Immutable cache headers for hashed assets and music; favicon. Decoded-music cache capped at 3 tracks on desktop / 2 on touch (was 6, ~330 MiB on a phone). Music decodes serialized. Shaper curves memoized; click loops built once. | Worst `audio_apply` JS 7.0 / 14.4 ms | **3.4 / 2.2 ms** | 2 + 2 |
| | | Music decodes in a Title↔Spellcraft↔Wardrobe walk: 8 | **2** | |
| `fix-ui-perf` | UI glyph atlases warmed on the idle Title (one text style per frame, from 0.5 s). | Cold Title→Spellcraft: 3 atlas uploads (512²), worst frame CPU median 83 ms, painted median 199 ms | **0 uploads, 42 ms, 150 ms** | 3 + 3 |
| | | Title→Wardrobe: 2 atlas uploads | **0** | |
| `perf-bot-sim-borrow` | Bot-seat input borrows the sim instead of cloning it (cells and all) on every bot tick. | Up to 8 × 2.4 MB copies a frame on Large, about 140 MB/s of allocation | **0 copies** | by construction |
| `perf-inspect` | Playtest perf inspector (§3). | — | Verified end to end: report with GPU, percentiles, 23 events, hitches attributed to `blast 1 (1 Ultimate) · 582 particles` | 1 |

Visual parity: the mid-Hellfire screenshots (main vs batched) show the same particle cloud,
shockwave rings, core flash, scorch and damage number. Nothing was made smaller.

Not settled on SwiftShader: frames with a >100 ms gap. main had 1–4 per ~130 chaos frames. The
batched build had 6–8 per ~150 before padding each layer's mesh to a power-of-two quad bucket, and
2–3 per ~150 after. The counts are small and SwiftShader raster dominates frame gaps (~60 ms), so
the client lead tracks this as an automated device comparison using inspector captures.

Status (2026-12-14): `fix-perf-cache` is live (33c7a69) and `fix-ui-perf` is live (51b9482).
`fix-wasm-memory`, `perf-inspect` and `perf-bot-sim-borrow` are rebased on SIM 17 and going
through the PM in that order.

Merge order: `perf-inspect` builds on `fix-wasm-memory` (it reads the batched particle layer).
The others are independent. `fix-wasm-memory` adds one `mod` line to `main.rs`, which Party-2 also
edits, so expect a trivial conflict.

## 2. Other findings, ranked by player impact

From a read-only review of the client and the QA reports. Ranked by what a player would feel.
"Verified" means the code path was read end to end; costs are estimates unless measured.

1. **Every live-match frame compares the whole cell grid** (verified). `crates/client/src/scene.rs:169`
   `MatchView::sync`, called every frame from `game.rs` `follow_match`, compares every cell
   (590k on Large, 147k on Small) against the shadow copy, even when no tick ran. `Cell`'s derived
   `PartialEq` is compared element by element in a build compiled at opt-level `s`. Estimate:
   1–4 ms per frame on a phone on Large, on every frame of every match. **Fix:** feed the sim's own
   render-dirty chunks (`Sim::drain_render_dirty`) through and fall back to the full compare only
   when the lockstep replaces the sim (rollback, resync, snapshot join). Needs the netcode owner
   (Fable) to confirm a "sim replaced" signal, so it was not done in this pass.
2. **Projectile glows mint a GPU material per projectile per frame** (verified). `sprites.rs:1593`
   writes a continuously pulsing colour; in Bevy 0.20.1 each new colour is a new material, uniform
   buffer, bind group and draw. Rounding the pulse doesn't help: the cache evicts a material as
   soon as no sprite holds it. Chains with many bodies (up to `MAX_BODIES` = 256) multiply it.
   **Fix:** draw glows through a `QuadBatch` like the juice layers.
3. **The whole web build is opt-level `s`** (config verified, cost not measured). `Cargo.toml`
   `[profile.web]` covers the sim's hot cellular-automaton loop and the client loops above.
   **Try:** `[profile.web.package.sim] opt-level = 3` (and maybe `client`), then measure wasm size
   and tick time. This should not affect determinism (integer-only sim), but re-run INV-2 and the
   golden replays anyway. It needs the PM, since it touches `Cargo.toml`, and should be weighed
   against the Size-1 track, which is pushing the other way (opt-level `z` vs `s`) under the
   5.25 MB brotli budget: per-package opt-level 3 for `sim` alone is the cheap middle ground.
4. **Remaining UI transition cost (P1-4)** (verified by QA). `UiShell::snapshot()` is rebuilt
   three times per frame (`ui_view/mod.rs` sync and measure, `tooltip.rs`), about 1,200
   allocations per frame on Spellcraft, and each Spellcraft rune card is ~5 UI entities. Party-2
   and Fix-TooltipLP are editing those files, so this was deferred. **Fix after they land:** cache
   the snapshot with a dirty flag, and merge each card's label and value into one `Text` with a span.
5. **Light and composite materials are re-prepared every frame** (verified, cost suspect).
   `post.rs:577-659` writes fields through `get_mut` every frame, so Bevy rebuilds both bind groups.
   Some parameters (rain lean, flash) really change every frame; the light-emit material only needs
   rebuilding when lights move. Low-to-medium impact.
6. **The rain skyline is scanned column-major every 4th frame** (verified). `post.rs:216` walks
   each column top-down, a cache-hostile pattern costing up to ~590k reads on Large. **Fix:** scan
   rows, tracking unresolved columns, or only dirty chunks' columns.
7. **Cell packing for the texture upload goes byte by byte** (verified). `world_render.rs:271`
   uses `flat_map(to_bytes)` with no reserve. In big chaos (more than half the chunks dirty) it
   packs all 2.36 MB that way. **Fix:** reserve, and copy rows as bytes.
8. **The paint overlay rewrites 84 ring sprites per frame while aiming**, and `hide_all` writes
   `Visibility` on every pooled sprite every frame (`paint.rs:715-834`). **Fix:** change guards,
   or a `QuadBatch`.
9. **Small per-frame copies:** `game.rs:403-449` copies all spellbooks (`to_vec`, ~32 allocations)
   every frame, and three places match projectiles to sprites in quadratic time (`game.rs:448`,
   `sprites.rs:1534`, `sprites.rs:1559`). Low.
10. **World Canvas hashes the whole 147 KiB grid every frame** (`ui_view/canvas.rs:48`, QA-verified).
    Editor only. **Fix:** a revision counter or an `Arc` pointer check.
11. **Mobile audio memory:** decoded music is ~55 MiB per track. `fix-perf-cache` caps it at
    2 tracks on phones, but streaming music through `HTMLAudioElement` would remove the decoded PCM
    and the decode-thread contention entirely. Worth trying if real-device reports show memory pressure.
12. **Flaky test** (process, not perf): `play::tests::hud_spell_cooldowns_reflect_local_seat_not_active_opponent`
    fails 1–2 runs in 30 on a branch that doesn't touch `play.rs`. The relay host is pumped with
    wall time while the sim advances by fixed steps. Reported to the lead for an owner.

Checked and fine: the cell texture upload is per dirty rectangle into a reused texture; state
hashing is periodic and cached per chunk; audio JSON is only built for non-empty batches; the post
passes run at cell or quarter resolution; render targets are reallocated only on size change; the
phone DPR is capped at 2×.

## 3. Playtest perf inspection (design)

**Problem.** "It's laggy" from a friend's phone carries no data: which device, which GPU, how bad,
and when.

**What's built (branch `perf-inspect`):**

- **Always-on, cheap frame ring** in `lifecycle.js`: one `requestAnimationFrame` callback writes real
  frame intervals into a 1,800-entry `Float32Array` (30 s at 60 Hz). Hidden tabs are skipped so a
  tab switch never reads as a hitch.
- **Spike capture with cause attribution.** A frame ≥ 50 ms that is also ≥ 2.5× the device's running average frame (so a slow device's every frame is not a hitch; that shows in the percentiles) is recorded with the game events of
  the 1.5 s before it and the latest 4 Hz context snapshot. `lifecycle.rs` sends the events, once
  per change only: screen changes, match start, turn phase, casts, blasts (with Ultimate count and
  live particle count). The context snapshot holds screen, net mode, entity and particle counts,
  frame CPU, sim tick ms and WASM heap.
- **Overlay** (F9 any time, or `?perf=1` at boot) shows FPS, frame p50/p95/p99/max over the last 10 s,
  hitch count, CPU and tick ms, WASM heap and peak, quality tier, DPR and canvas size, entity and
  effect counts, and the last hitch with its likely cause. It is built only while shown.
- **Report**: `Copy report` / `Save report` buttons in the overlay, and
  `window.__artificers_perf_report()` for scripts. Schema `artificers.perf.v1` includes the device
  (user agent, cores, rough memory, screen, DPR, touch), the GPU string (unmasked renderer, e.g.
  `Adreno (TM) 650`), perf URL flags, the quality tier, frame stats, hitches with causes, the last
  120 events and context samples, the WASM heap peak and audio costs.
  **Privacy:** no names, room codes, seat tokens, IPs or typed text. The report never leaves the
  device unless the player copies or saves it, and the overlay says so.
- **Operator view:** `node scripts/perf-summary.mjs reports/*.json` prints one row per report
  (browser/OS, GPU, fps, p50/p95/p99, worst, hitches, memory) and a ranking of hitch causes;
  `--spikes` lists every hitch with its events.

**Why this shape.** It works on every device with zero server work. It is cheap when hidden, so it
can stay on in production, and the hitch-to-event link answers the first question ("what was
happening?") that a bare FPS number cannot.

**Next (proposed, not built): opt-in upload.** A "Send to devs" button that POSTs the same JSON to a
relay endpoint (`POST /api/perf`, 64 KiB body cap, per-IP rate limit, in-memory ring of the last
~200 reports plus one structured log line each). The operator would read them with the summary
script. It needs a critical security review under hard rule 7, because it is a public write
endpoint carrying device strings, and an operator decision on retention. For current
measurements, capture the report locally with the browser driver. See
[measurement owners](../playtest/coverage-map.md#measurement-owners).

## 4. Recommended next

1. **Revisit the frame gaps on hardware.** Under rule 14, the client lead owns a scripted
   replay that reads the inspector from the page and counts gaps above 100 ms. Include an
   Adreno 650 run and use `node scripts/perf-summary.mjs reports/*.json`. Keep this open
   until an agent can collect the device results.
2. **Finding 1 (full-grid compare)** with Fable: the largest steady per-frame cost left in every
   match, and it grows with map size.
3. **Finding 2 (projectile glows into a `QuadBatch`)**, plus the paint overlay (finding 8): the
   same treatment that fixed juice, for what's left in chain-heavy chaos.
4. **Finding 3 (sim at opt-level 3)**: cheap to try, possibly a large tick-time win on phones.
5. **Finding 4 (UI snapshot caching)** once Party-2 and Fix-TooltipLP land.
6. **Opt-in report upload** (§3 "Next") once the operator wants it, after a critical security review.

Sprites used in this pass (fly-dispatch compute, all torn down):
- Builds and profiles: `perf-eng`, `perf-eng2`.
- Gates: `perf-g-cache`, `perf-g-bot`, `perf-g-ui`, `perf-g-insp`, `perf-s17-g-{wasm,insp,bot}`.
- Briefly started and stopped on the old base: `perf-r-g-{wasm,insp}`.

`perf-eng`, `perf-g-ui`, `perf-g-bot` (first run) and `perf-s17-g-wasm` stalled. Those hosts
booted with ~10 GB of 16 GB already "used" and no process holding it, and a native client link
then ground to a halt with swap full. That gate was re-run locally.

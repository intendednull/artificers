# Browser client frame breakdown (2026-12-15, phase 5)

Tool: `scripts/perf-frame.mjs` (raw CDP over the Playwright Chromium plumbing, no npm deps). Each
scenario opens an isolated page, waits for steady frames (no frame callback over the quiet
threshold for 1 s), then records for 4 s:

- **Renderer main-thread CPU** from Linux `/proc` (`utime+stime` of the renderer process's main
  thread), in ms over the 4 s window. This is CPU time, so other tenants stealing wall time do not
  inflate it; SwiftShader GPU-process CPU is measured separately and excluded from the client CPU
  numbers.
- **V8 sampling CPU profile** (`Profiler`, 200 µs): self ms by function, grouped into wasm crates
  (`sim`, `client`, `ui`, `bevy`, `wgpu`, allocator/std, audio, other), JS, WebGL/webapi bindings,
  GC and idle.
- **Chrome trace** (`Tracing`: `devtools.timeline,v8.execute,blink.user_timing`,
  `disabled-by-default-devtools.timeline.frame`, `v8.gc`): self ms per event on the renderer main
  thread (DOM PrePaint, GC, etc.).
- **In-page counters**: `requestAnimationFrame` callback and frame-gap percentiles, WebGL2
  `texSubImage2D` calls/bytes, `bufferData` calls/bytes and 144-byte uniform uploads, draw calls,
  `createBuffer`/`deleteBuffer`/`createTexture`, WASM heap pages.

Run:

```sh
# full flake shell; dist/ built with trunk build (debug) or release web profile
nix develop --command node scripts/perf-frame.mjs --dist dist \
  --out tests/out/frame.json --secs 4 \
  --scenarios title,spellcraft,match,trial,chaos,bench-storm,bench-starter
```

Scenarios: `title`, `spellcraft` (Spellforge), `match` (Quick Duel starter map, HUD + world),
`trial` (Trial Lab sandbox), `chaos` (Trial Lab casting Hellfire Deluge + Powder Keg Barrage),
`bench-storm` and `bench-starter` (`?bench=1&bench_scene=storm|drowned_apothecary`, world-only
without the UI plugin). `--no-profile` records rAF/GL/CPU counters without profiler/trace.
`?bench_scene=<scene>` is a new bench-only query option to run one benchmark scene in isolation.

All numbers below are on a Fly Sprite, 1280×720, 1× DPR, headless Chromium with SwiftShader
WebGL2, 3 interleaved base/candidate rounds × 4 s, medians. `rustc 1.97.1` (flake). SwiftShader
rasterizes on the CPU (the GPU process burned 20–30 s of CPU per 4 s here), so absolute frame times
and the GPU process are not representative; the renderer main-thread CPU and its breakdown are the
CPU-side numbers we optimize. DOM layout/style/paint is negligible (canvas-only page: PrePaint
3–5 ms per 4 s, GC events <1 ms per 4 s); JS glue is ~10–15 ms per 4 s; almost all client work is
WASM (Bevy ECS/UI/render, wgpu, client code, sim) plus WebGL call time.

## Breakdown outside the sim (candidate, ms of sampled WASM CPU per 4 s)

| Scenario | sim | client | ui | bevy | wgpu | alloc/std | other wasm | JS | webapi |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| title | 2.3 | 37.9 | 12.3 | 160.0 | 78.2 | 21.6 | 8.2 | 11.3 | 63.3 |
| spellcraft | 3.6 | 44.3 | 48.3 | 171.1 | 92.2 | 28.7 | 10.3 | 10.5 | 57.7 |
| match (Quick Duel) | 7.1 | 50.8 | 38.1 | 178.4 | 75.6 | 35.7 | 11.4 | 13.9 | 65.5 |
| trial (Trial Lab) | 4.8 | 43.6 | 34.5 | 169.0 | 76.7 | 28.1 | 6.7 | 15.4 | 50.8 |
| chaos (Ultimates) | 123.2 | 87.2 | 58.5 | 283.8 | 85.3 | 66.0 | 14.7 | 15.1 | 68.8 |
| bench-storm (world-only) | 201.6 | 46.7 | 4.5 | 229.6 | 93.0 | 27.7 | 11.0 | 12.7 | 63.3 |
| bench-starter (world-only) | 5.5 | 42.5 | 6.9 | 154.7 | 72.1 | 18.7 | 10.5 | 10.8 | 59.1 |

Notes:
- `bevy` (ECS schedule, UI layout/render, sprite/text/mesh prepare, post/camera systems) is the
  largest non-sim group on every UI scene (43–50% of sampled WASM) and ~37% on storm; `wgpu`
  command encoding/submission is 12–24%. These are engine-level per-frame costs; the client
  changes below cut the parts we own (UI snapshots, material churn, batch writes, skyline).
- `client` includes `ui_view` (sync/measure/refresh/input/tooltip/testbox), `game`
  (tick_world/refresh_actors), `sprites`, `juice`, `post`, `world_render` pack, `audio`,
  `play`/`hub` glue. On chaos it is mostly juice/particles (`QuadBatch::push`, `juice::events`,
  `post::update`); on storm it is `post::update`, `world_render::pack`, `sprites`/`audio`.
- `ui` is the `ui` crate (model view snapshots) plus `bevy_ui` layout helpers matched by the
  grouping; on spellcraft it is ~12% of WASM CPU (54 rune cards + tooltips).
- `alloc/std` is dlmalloc, `__rdl_*`, `hashbrown`, `core`/`alloc` — it dropped from 36.8→13.9 ms
  on spellcraft and 42.7→35.7 on match after QaId `Arc<str>` and snapshot caching.
- `webapi` is V8 time in native WebGL/Canvas calls (includes SwiftShader back-pressure); JS glue
  is ~1–3% and GC/allocation in V8 is small (~0.1–1% of wall time in trace, GC events <1 ms/4 s).
- **Catch-up scheduling**: `tick_world` runs up to 8 sim ticks/frame inside a 10 ms slice; on
  storm, browser bench reports 4–5 ticks/frame at ~1.4 ms/tick (sim ~6 ms/frame of ~15 ms CPU
  in the debug build), so the sim is ~40% of storm frame CPU and the remaining ~60% is the
  client/render stack above. `bench_scene` makes the storm/calm split repeatable.

## Cell upload / textures / effects (per 4 s unless noted)

| Metric | storm (world-only) | match (Quick Duel) | chaos (Ultimates) | spellcraft |
| :--- | ---: | ---: | ---: | ---: |
| pack (`extract_cells`, V8 sampled) | ~0.5–2 ms | <1 ms | ~2–4 ms | 0 |
| `write_texture` calls (Probe `write_us`) | ~80–100 µs/frame (10 rect writes) | ~0–10 µs/frame | ~10–30 µs/frame | 0 |
| GL `texSubImage2D` calls / bytes | ~100–160 / 4–12 MB | ~10–20 / 0.5–2 MB | ~80–120 / 4–8 MB | 0–30 (atlas) |
| GL `bufferData` calls / 144-byte uniform uploads | ~150–250 / ~40–70 | ~80–110 / ~15–25 | ~200–300 / ~50–90 | ~180–240 / ~50–90 |
| draw calls/frame (p50) | ~34 | ~35–45 | ~40–55 | ~30–40 |
| WASM heap | ~8–10 MiB | ~8–10 MiB | ~10–13 MiB | ~8–9 MiB |

GL counters are per 4 s deltas (except where /frame is shown); they vary with frame count and
SwiftShader back-pressure. `write_cells` and `extract_cells` are already small after the phase-1
memcpy pack (full 1024×576 grid 143 µs); glow/decals/particles are batched through `QuadBatch`
(one mesh per layer), and the remaining chaos cost is writing/filling those vertex buffers each
frame and Bevy's mesh prepare (`write_packed_vertex_buffer_data`) plus text layout for damage
numbers/callouts.

## Trustworthy vs not

- **Trustworthy for deltas**: renderer main-thread CPU ms (`/proc`), sampled WASM function
  attribution, frame counts at fixed wall time, GL call/byte counters, WASM heap pages. Same
  host, interleaved base/candidate rounds.
- **Not absolute**: frame ms/fps and GPU-process CPU under SwiftShader; DOM PrePaint/GC are
  trustworthy in magnitude (tiny) but SwiftShader timing makes frame gaps meaningless as a phone
  prediction. A real GPU will move work off the GPU process, so the Bevy/wgpu CPU share may be
  similar or slightly lower relative to client CPU.

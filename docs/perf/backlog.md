# Performance backlog (deferred / operator-gated)

Items measured or identified in the perf pass (phases 1–6) that were deliberately not implemented,
with the evidence needed to pick them up. Linked from PR #2.

## 1. Hash-changing sim optimizations (operator-gated, hold off)

The simulation is bit-identical by contract today (`SIM_VERSION`/`PROTO_VERSION` unchanged, golden
replays not re-recorded). The following could cut tick time further but would change simulation
output bytes (and usually replays/snapshots), so they need an operator decision, a `SIM_VERSION`
bump and re-recorded goldens before implementation. Measured evidence is in
`docs/perf/breakdown.md` (phase 4) and `docs/perf/2026-12-15-phase4.md`.

### 1a. Settled-chunk / wake-semantics changes
- **Idea:** keep chunks asleep longer, avoid waking whole spans for visual-only or one-cell
  changes, or change how `awake`/dirty spans are maintained (e.g. per-row sleeping, finer wake
  masks, lazy wake on write). CA already skips chunks outside `State::awake` spans; this would
  change *when* cells are visited, so tick output changes.
- **Expected win:** CA is 62–99% of tick time native and 64–99% wasm (phase 4 breakdown); calm/
  medium scenes with localized activity have the most sleeping headroom; storm/flood-style fully
  awake scenes gain little. `ca_scan` + inlined update + `fall`/`rise` dominate callgrind.
- **What changes:** sim tick output / state hashes / snapshots / dirty rects; golden replays must
  be re-recorded; `SIM_VERSION` bump; netcode lockstep compatibility (old clients/replays rejected
  or migrated). `PROTO_VERSION` only if wire/snapshot format changes.
- **Risk:** high — determinism, rollback/resync, replay compatibility; subtle interaction with
  `MOVED`, reaction queues and wake propagation.
- **Measurements:** phase 4 breakdown (`docs/perf/breakdown.md`), callgrind paint/flood; rejected
  bit-identical micro-variants in phase 4: `ca_scan` split ltr/rtl incremental index (+10.7%
  flood Ir), `update` Air-first reorder (+0.1%), conduct direct-neighbour rewrite (neutral).

### 1b. Cell / state data layout changes
- **Idea:** pack `Cell` differently (e.g. split hot material/flags from aux/shade, SoA arrays,
  chunked cell storage, 32-bit packed cell) to improve cache locality and shrink scan/move work;
  possibly change `State`/`Cell` layout and snapshot encoding.
- **Expected win:** CA scan/move/reaction loop is the dominant tick cost; a compact hot-cell layout
  could plausibly cut CA time by a double-digit percentage on S/M/L, biggest on large maps where
  grid traffic dominates. Not measured with a prototype yet (would require a hash-changing
  branch).
- **What changes:** `Cell`/`State` serialization/snapshot bytes, state hashes, golden replays,
  `SIM_VERSION` bump; snapshot/proto changes if `PROTO_VERSION` covers them. Visual output must be
  preserved by keeping material/aux/flags/shade semantics identical.
- **Risk:** high — wide surface area (sim, client `MatchView`/render pack, harness, proto
  snapshot), determinism/overflow rules, wasm/native layout parity, replay format migration.
- **Measurements:** phase 4 per-phase breakdown + callgrind; `stamp` row clipping already kept
  (bit-identical) in phase 4.

### 1c. Cheaper reaction dispatch / reordered reaction evaluation
- **Idea:** precompute per-material reaction candidates or dispatch tables, avoid scanning
  reaction rules per cell, batch reactions per tick, or reorder independent reactions to improve
  branch/cache behaviour. Any reordering that changes RNG draws or write order changes output.
- **Expected win:** effects are second on reaction/spell scenes (alchemy 16%/13% native/wasm,
  volley 15%/12%, runes 13%/10%, dig 8%/5%, blast 8%/6%, react 7%/5% — phase 4); CA-side
  reactions are part of the 62–99% CA share, so dispatch savings apply broadly. A bit-identical
  version can be attempted first; hash-changing reorders need the same gate.
- **What changes:** if evaluation order/RNG changes: sim output/hashes/snapshots/goldens,
  `SIM_VERSION` bump. A pure lookup-table rewrite that preserves order could stay bit-identical.
- **Risk:** medium–high; RNG/order sensitivity, content table compatibility.
- **Measurements:** phase 4 breakdown; phase 1–3 reaction/stamp optimizations already kept
  bit-identical.

## 2. Client / render items deferred under no-visible-change

- **UI entity/text merge in Spellforge** (phase 5 profile: `ui` ~12% of WASM CPU on Spellcraft;
  each rune card ~5 UI entities; `bevy_ui_render::prepare_uinodes`/`clip_polygon`/layout scale with
  entities). Merging label+value into one `Text` span could cut entities/layout cost but risks
  pixel/layout changes and UI-walk bounds; not attempted.
- **World Canvas / Anvil / Wardrobe per-frame work** — already revision/key guarded; no timing
  benchmark per editor screen (phase 5 `perf-frame.mjs` covers title/spellcraft/match/trial/chaos/
  bench maps).
- **GPU and device timing.** The client lead owns automated frame and GPU runs on target
  hardware. The Live Trial builder owns Android Chrome emulation and network profiles.
  Collect the inspector report from the browser driver, then run `scripts/perf-summary.mjs`.
  Keep SwiftShader deltas and device measurements separate. Track these
  [automation gaps](../playtest/coverage-map.md#measurement-owners) until a repeatable run exists.

## 3. WASM size / load-time follow-ups (phase 6)

- **Done in phase 6:** removed unused Bevy `ui_picking` feature (~128 KB brotli) and switched
  wasm-opt to `-Oz --converge` (~19 KB brotli; ~2.8 MB raw); headroom 7.7 KB → 150.4 KB. Release
  UI walk green; see `docs/perf/2026-12-16-phase6.md`.
- **Not taken:** lowering client/ui/sim opt-level (operator: never trade runtime speed for bytes;
  keep sim opt-level 3). Budget stays 5.5 MB; raise via `scripts/check-wasm-size.sh` with a PR
  note if a future speed win needs it (operator decision 2026-12-16).
- **Possible future shrink (not needed for opt-level 3):** removing Bevy's unused `png` feature
  (content uses its own `png` crate), unused `web-sys` features, per-crate opt-level `z` for cold
  crates (content/startup only), compressing/lazy-loading embedded fonts/RON, replacing
  `serde_json` on the client, or trimming unused font glyphs. Each needs size + visual/UI-walk
  verification; free headroom is already enough for the sim opt-level-3 build.

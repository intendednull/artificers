# Performance coverage matrix

What the benchmarks and gates actually exercise, and what remains uncovered. Legend:
**M** = directly measured by a timing benchmark (`perf-bench` / `perf-client` / `time_net_paths`);
**E** = exercised inside a measured scenario or test (may affect the number, but not isolated);
**G** = covered only by correctness gates (golden replays, INV-2, UI walk, P2P/E2E);
**—** = not covered by a performance benchmark yet.

## 1. Scenarios and modes

| Workload | churn | flood | liquids | fire | blast | spells | volley | react | paint | dig | runes | live | alchemy |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Solo Sandbox CA (unbudgeted) | M | M | M | M | M | — | — | M | — | — | — | — | — |
| Open Sandbox six seats | — | — | — | — | — | M | M | — | M | M | M | — | M |
| Live Trial (`MatchMode::Live`) | — | — | — | — | — | — | — | — | — | — | — | M | — |
| Turn-based duel / phase machine | E/G | E/G | E/G | E/G | E/G | — | — | — | — | — | — | — | — |
| Budgeted CA (`ca_step_budgeted`) | — | — | — | — | — | M | M | — | M | M | M | M | M |
| Normal live cooldowns | — | — | — | — | — | M | — | — | — | — | — | M | — |
| NoCooldowns / sandbox tools | — | — | — | — | — | — | M | — | M | M | M | — | M |
| Map sizes S/M/L | M | M | M | M | M | M | M | M | M | M | M | M | M |
| WASM (`wasm32-wasip1`) | M | M | M | M | M | M | M | M | M | M | M | M | M |
| Golden replays / INV-2 | G | G | G | G | G | G | G | G | G | G | G | G | G |

`XS`, `WIDE` (1024×256) and `TALL` (256×512) are accepted by `--size` and covered by
`hash_trail_sized`/map-size tests, not by the default S/M/L timing matrix. Turn-based matches
are covered by golden replays and `time_net_paths` (a turn-based replay), not by a dedicated
scripted turn-phase benchmark.

## 2. Materials (all 28 shipped ids)

| Material | Scenarios exercising it | Notes |
| :--- | :--- | :--- |
| Air | all | empty cells, gases move into it |
| Bedrock | all levels | borders/floor |
| Stone, Dirt, Wood, Metal, Ice, Gunpowder | churn, flood, spells, volley, liquids, fire, blast, react, dig, runes, paint, live, alchemy | terrain, structures, reactions, blast hardness tiers, corrosion |
| Crystal, BouncyShroom, Sand, Snow, Brimstone, Ash, Slime, ArcaneFlux, HexOoze, ToxicGas, OilVapor | react, runes, alchemy, paint (material list), dig/runes constructs/transmutes | added in phase 2; all 26 non-air materials appear in `react` |
| Water, Oil, Acid, Lava | liquids (heavy flow), react, fire, blast, runes, alchemy, paint | density/displacement, acid corrosion, lava/water, sand/lava |
| Ember, Smoke, Steam, Fire, Electricity | fire, blast, react, runes, alchemy, churn/flood | timers, ignition, gas flash, conduction |

## 3. Reaction families (`content/reactions.ron`)

| Reaction family | Covered by | Status |
| :--- | :--- | :---: |
| Acid corrodes Stone/Dirt/Wood/Ice/Metal (smoke, toxic gas) | react, liquids, alchemy, runes | E |
| Lava + Water → Stone + Steam (both sides) | liquids, react, runes | E |
| Water/Fire, Ember/Water, Fire/Snow quench | react, fire, runes | E |
| Wood/Oil/BouncyShroom/Brimstone ignite from Igniter; fire spreads | fire, react, blast, runes | E |
| Ice/Snow melt near Fire/Ember/Lava; Steam condenses on Ice | react, liquids, runes | E |
| Gunpowder chain Explode (all igniters + electricity) | blast, react, flood, runes, alchemy | E |
| Electricity Conduct through conductive tag (Water/Metal) | react, flood, runes, alchemy | E |
| ToxicGas/OilVapor FlashFill (gas flash) | react, runes, alchemy | E |
| Slime + ArcaneFlux/Electricity Explode (slime_flux) | react, runes, alchemy | E |
| Brimstone + Water (steam/toxic gas) | react, runes | E |
| Sand + Lava → Crystal (Glassblower) | react, runes | E |

All 20 shipped reaction rules are exercised; exact per-rule event counts are not asserted by the
benchmarks (correctness is covered by CA fixtures and golden replays).

## 4. Cell features, timers, flags, effects

| Feature | Covered by | Status |
| :--- | :--- | :---: |
| `MOVED` scan flag, dirty spans/chunks, render dirty rects | all CA scenarios, client `MatchView::sync`/`pack` | M |
| `AuxRole::Lifetime` (fire/ember/electricity), `Decay` (smoke/steam/gases), `Budget` (acid) | fire, react, flood, runes | E |
| `BURNING` flag/stand-in, burn emission | fire, react, blast, runes | E |
| `CHARGED` flag/stand-in, conduction flood (radius/cap) | react, flood, runes, alchemy | E |
| `DECAL` tombstone flag | live (only if deaths occur), UI walk correctness | —/G |
| Effects: Explode, ShatterWave, Stamp, Conduct | blast, react, dig, runes, paint, alchemy, volley | E |
| Effect queue cap / 16-per-tick drain | react, blast, volley, alchemy (mean queue near cap) | E |

## 5. Spells, runes, spellbooks, utilities, statuses

| Category | Coverage | Status |
| :--- | :--- | :---: |
| Ignis, Volta, Vial, Geoclast and Zephyr | `runes` uses all five. `spells` and `volley` use the first four with and without cooldowns. | M |
| SIM 33 workshop, 41 choices on 36 cards | `runes` uses six books. `runes_books` rejects any missing active workshop choice, including Carry or Warp. The input script rotates seats and casts a Swift every eighth round. | M |
| Brush and `CastStroke` | `paint` alternates Stone Brush and an enhanced Ice Brush across shortcuts 1 and 6 | M |
| Dig, Shatter, Create Terrain and material damage | `dig` (Geoclast/Volta aimed down), `runes`, `blast`, `paint` | M |
| All six swift utilities (Blink, Bridge Wood/Ice, Grapple, Gust, Cleanse) | `runes` (one per seat, scripted Swift), `live` | E |
| Statuses Wet/Oiled/Burning/Corroding/Choking/Chilled | contact stains in `alchemy` (painted hazards on spawns), `live`, `runes` | E |
| Trigger chains / secondary casts | `runes` trigger+delivery pairs; starter books in spells/volley | E |
| Body modes Fly/Brush/Pillar/Pen/Marker/Stuck | runes, dig, paint, spells, volley, alchemy | E |
| Many projectiles/body cap, many artificers (SpawnDummy up to 16) | volley, runes, alchemy, live | M/E |

## 6. Calamities and match rules

| Feature | Coverage | Status |
| :--- | :--- | :---: |
| Sudden death LavaTide | `tide` (turn-based short phases, start_round=1, high HP: tide rows and turn machine active in a default 60/300 run); `live` can also reach it with a long warmup | M |
| Round limit / outcome / forfeit / remove_seat | golden replays, CI, P2P/E2E; not in tick benchmarks | G |
| Live timers, status DoT period, contact caps, respawns | `live`, `alchemy` | E |
| Open Sandbox dynamic seat ops: NoCooldowns, Paint, SpawnDummy | `volley`/`paint`/`dig`/`runes`/`alchemy`; `Control` is refused in open sessions | E |

## 7. Networking / lockstep / replay path

| Feature | Coverage | Status |
| :--- | :--- | :---: |
| Sim tick inside a real turn-based replay | `time_net_paths` (golden replay, 600 ticks) | M |
| Periodic `state_hash` (turn/snapshot checkpoints) | `time_net_paths` | M |
| `Sim::snapshot` (canonical postcard) | `time_net_paths` (590,684-byte snapshot) | M |
| `Sim::restore` validation/rebuild | `time_net_paths` | M |
| Lockstep speculation + rollback/resimulation (real `proto::Lockstep` Forfeit mismatch → snapshot restore + log replay + respeculation) | `time_net_paths` `net rollback median` | M |
| Golden replay trail verification, INV-2 native vs wasm | `scripts/ci.sh`, `artificers-cli replay verify` | G |
| Lockstep rollback on resync, donor snapshot chunk transfer, relay/P2P transport | relay/P2P/E2E tests and UI walks; no timing benchmark | G/— |

## 8. Client / render / upload path

| Feature | Coverage | Status |
| :--- | :--- | :---: |
| Choosing the cell upload (a tenth, half, all chunks dirty; S/M/L) | `perf-client` `time_cell_rects` | M |
| `MatchView::sync` sim→client shadow + dirty rects (idle/edit; S/M/L) | `perf-client` `time_match_sync` | M |
| Native headless frame benchmark (sim ticks, pack/write, CPU frame time, dirty chunks) | `scripts/perf-render.mjs --modes native` (runs native client `--headless --bench`, repeated, JSON); needs a GPU driver (headless Fly Sprite has no Vulkan) | M (GPU host) |
| Browser rendered frames, draw calls, uniforms, WASM heap, F9 inspector | `scripts/perf-render.mjs --modes browser` (wraps `web-bench.mjs --query bench=1`, repeated, JSON; verified on SwiftShader Sprite); `scripts/perf-chaos.mjs` records the inspector report via CDP | M (software rendering) / — (mobile hardware) |
| Browser client frame breakdown outside the sim (V8 profile + trace + rAF/GL + renderer main CPU) | `scripts/perf-frame.mjs` on title/spellcraft/match/trial/chaos/bench-storm/bench-starter (`docs/perf/breakdown-client.md`); `bench_scene` isolates one bench map | M (SwiftShader CPU deltas) |
| Whole matches with the ready-made books, one after another: script time, uploads by shape, page memory (desktop; slow phone with `--slow 4`) | `scripts/perf-match.mjs --style live` (six players) or `--style turns` (four) | M (software drawing, so compare script time, not frame rates) |
| UI layout, input, screens, visual parity | `scripts/ui-walk.mjs`, `cargo nextest -p client`, UI suites | G |
| Audio synthesis/cache/music streaming | client tests, browser audio-cache script; not in timing benchmarks | G/— |
| Release WASM size / cold-load timeline | `scripts/check-wasm-size.sh`, `scripts/perf-load.mjs` (unthrottled + `--throttle-kbps`; fresh context, `.br` serving); `docs/perf/2026-12-16-phase6.md` | M |

## 9. Known remaining gaps / next scenarios

1. **Lockstep resync and donor snapshot chunk transfer** — rollback/resimulation is measured by
   `time_net_paths`; resync and snapshot chunk assembly/compression remain correctness-tested but
   not timed. The expensive parts (`Sim::snapshot`/`restore`/`state_hash`) are measured.
2. **Mobile performance.** Use `scripts/perf-render.mjs` for native and browser benchmark scenes,
   `scripts/perf-chaos.mjs` for the browser inspector report and `scripts/perf-frame.mjs` for the
   client frame outside the sim. The Live Trial builder owns Android Chrome emulation and
   synthetic network profiles. The client lead owns the automated hardware run for comparison.
3. **Per-system tick breakdown** — now measured natively and in wasm via the non-default
   `profile` feature (`docs/perf/breakdown.md`); `sim` stays integer-only with a harness clock
   callback, compiled out unless enabled. Fine-grained reaction/movement timing inside CA still
   relies on callgrind function/line attribution.
4. **`DECAL` / tombstone rendering** — correctness covered, not a perf scenario.
5. **GPU coverage.** SwiftShader gives software-rendered deltas. The client lead owns scripted
   GPU captures with the same scene, input, renderer settings and frame history. See
   [measurement owners](../playtest/coverage-map.md#measurement-owners) for the required evidence.

## 10. How to extend

Add a `Scene` in `crates/harness/src/arena.rs` (`parse`, `name`, `is_spell_scene`, level
generator), a sim builder/input policy in `crates/harness/src/lib.rs`, add the name to
`ALL_SCENES` in `scripts/perf-bench.mjs`, and add it to the determinism/invariant test in
`crates/harness/src/lib.rs`. Keep inputs deterministic and pure functions of `(scene, seed, tick,
w, h)`.

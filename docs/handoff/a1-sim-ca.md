# Handoff: A1 sim grid + CA (merged 24e70f5, 2026-12-10)

Author: A1 implementer (Opus), transcribed by the PM from its final report.

## What exists
- **Grid + CA** (`crates/sim`): per-chunk dirty rects (32×32), scanned bottom-up with x direction
  alternating by tick. Powders fall/slide; liquids fall and spread up to `flow`, denser displaces
  lighter (oil floats on water); gases rise, drift with wind, spread along ceilings; Fire flickers
  upward; Electricity stays put. Left/right/bottom edges are the abyss.
- **Timers keep cells awake:** Lifetime, Decay, burn, charge. Reactions sample one rng-chosen
  4-neighbour against the pair table, using BURNING/CHARGED stand-ins (`Tables.flags`).
- **Effects queue** (state, FIFO, 16/tick, cap 4096): `Explode` carves a crater (hardness ≤ power;
  explosive cells flash into Fire → chain detonation). `Conduct` floods CHARGED through conductors
  (radius 90, ≤ 4096 cells). A charged cell never starts a new flood; only a real Electricity cell does.
- **Fable's obligations:** MOVED is only set on writes the scan will reach this tick (INV-4 checked
  every tick in fixtures and arena test). Running timers keep their cell awake.
- **Hash/snapshot:** awake rects, wind and the effect queue are state (hashed, snapshotted). Restore
  validates INV-4 and the rects. `SIM_VERSION = 2`.
- **Fixtures:** `crates/sim/tests/ca_fixtures.rs` + 17 files in `tests/ca/` (each one flow rule or
  reaction, incl. napalm pond, wet vs dry wood over lava, gunpowder fuse chain, electricity pool flood).
  Each checks INV-4 per tick, incremental vs fresh hash, and INV-3 (restore + 30 lockstep ticks).
- **Harness:** `hash_trail` runs a busy 512×288 arena so INV-2 exercises the CA. `artificers-cli bench --scene
  churn|flood`.
- **Public API added:** `Tables::phase1_stub()`, `sim::phase1` (sfx class ids), `sim::fixture`
  (`run(Arc<Tables>, &str)`, `dump`), `Sim::check_cells() -> Result<(), CellViolation>`,
  `Burn.dousable` (oil on water burns to the waterline; wood is doused).

## Benchmarks (µs/tick, measured at 1-min load ~26: pessimistic)
| Scene | native mean / p99 | wasm32-wasip1 mean / p99 | budget |
| :--- | :--- | :--- | :--- |
| churn settled (typical) | 93 / 166 | 120 / 165 | ≤ 1500 ✔ |
| flood (worst case, all 144 chunks awake) | 2378 / 8732 | 3979 / 17993 | ≤ 4000 target, 6000 hard |
~27M instructions/tick on flood; no single hotspot. Bigger wins if needed: skip air runs per row,
per-row awake bitmask, or §2.9's Web Worker escape hatch.

## Decisions to review (Fable / Neon)
(a) Phase 1 stub ids are dense 0..16, not CD's 0..27; fixtures address materials by glyph/name.
(b) Igniter-side reaction rules exist alongside flammable-side ones (a lone spark otherwise dies).
(c) Energy cells move only when `density > 0` (implicit convention; could become a field).
(d) Explosions flash 1 in 8 destroyed cells (and every explosive cell) into `burning_as`; crater
    radius capped at 64; conduct radius 90 / cap 4096 are code constants.
(e) FlashFill queued as Explode until Phase 2 gases; CA ignores Warp and Polymorph (A3).
(f) Smoke stands in for ToxicGas in acid+metal.

## Open
- Clean benchmark at load < 10 (native + wasm), then reference-laptop Chrome once the client hosts the sim.
- Run the 17 fixtures against B1's real compiled tables; ideally a CI test in `content`.
- Wind is state but stays 0 until A2's turn machine draws it.
- Explosion damage/impulse to wizards and bodies: A2/A3. Phase 2: collapse, FlashFill, Sand→Crystal.

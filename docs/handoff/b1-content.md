# Handoff: B1 content (merged 2a67994, 2026-12-10)

Author: B1 implementer (Opus), transcribed by the PM from its final report.

## What exists
- API: `content::{load, load_presentation, compile, spellbooks, builtin::files}`; `ContentError`
  carries file + item and implements Display. `Tables::compute_content_hash()` lives in `sim`.
- `content/` files: materials, reactions, blasts, statuses, modules, utilities, calamities, flags, sfx,
  render, theme, audio (`patches` only; the `director` section is G1's), spellbooks/{ignis,volta,vial}.ron.
  Ignis is the default book.
- `crates/content/tests/ca_fixtures.rs` runs every `tests/ca/*.txt` through `sim::fixture::run` on the
  compiled shipped content: 19/19 pass.
- 21 unit tests: shipped data loads/compiles; every sfx class has a patch; Ignis/Volta/Vial wands match
  CD §3.4 points and mana exactly; fixed-point conversions; content_hash changes with sim data and sfx
  order but **not** with render colours; error cases incl. Fable's three aux-ownership rules.
- **83 `TUNE(neon)` marks** (`grep -rn 'TUNE(neon)' content/`): hardness, friction/bounce, densities,
  flow, wind, gas Decay (ToxicGas mean ~42 s), burn timings, stain rates, contact damage (Lava 30/s,
  Fire 12/s, Electricity 60/s, Acid 4/s), all reaction probabilities, blast radii/powers (bomb radius 9,
  reading CD's "18 px crater" as diameter), status thresholds, module speeds/gravity, charge_ticks,
  render bloom/grain/rain/sheen, theme fonts/frames/spacing, audio gains and voicings.

## Decisions to confirm
1. All 28 materials ship (dense ids), not just Phase 1's 17: Ignis binds Brimstone, Vial binds Slime,
   ArcaneFlux, ToxicGas; the 11 extras have movement, colour and a few reactions only.
2. Glyphs follow A1's fixtures (Wood `w`, Metal `m`, Ember `*`, Smoke `s`, Fire `f`, Electricity `e`);
   tech §5.2's map legend (Wood `=`) is stale.
3. Phase 1 physics/probabilities from A1's fixture-tested stub; CD kept where they differ (Acid+Metal →
   ToxicGas, Ember cools to Ash).
4. **Neon:** burning Oil gives Smoke, not OilVapor (vapour beside its own flames would flash-chain every
   oil fire).
5. **Neon:** Acid contact damage 4 hp/s (CD says "4 HP/tick" = 240/s).
6. Statuses without a row compile to an inert row; only Wet, Oiled, Burning, Corroding are authored.

## Open
- Lava Tide's "Acid on Ice/Metal maps" variant isn't modelled (needs a per-level choice): A3/B2.
- Brush stream 0.7 s, apex cap 1.2 s, drill width 14 px are code constants: A3 keeps them or asks for fields.
- `render.edge` / `anim` names are free strings until C2 fixes their closed sets.

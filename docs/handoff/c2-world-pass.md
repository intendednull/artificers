# Handoff: C2 world pass + client app shell (branch `c2-world-pass`)

Author: C2 implementer (Opus).

## What exists (`crates/client`)
- **`main.rs`** is a thin plugin list (D2 adds `UiViewPlugin` the same way). `config.rs` parses
  the URL query / CLI (`scene`, `seed`, `upload`, `shading`, `backdrop`, `intscale`, `zoom`,
  `input`, `bench`, `secs`, `headless`, `screenshot`, `shot_at`, `cast_at`, `aim_deg`).
- **`scene.rs`**: `GameData` (content `load` → `compile` → `load_presentation`), `Scene`
  (`drowned_apothecary` default, `gallows_bridges`, `cavern`, `storm`, `flat`,
  `synthetic-{low,high,max}`), `WorldSource` (real `Sim` or the C1 churn grid) with
  `cells()`, `drain_render_dirty`, `wizards()`, `bodies()`, `turn()`. Starter maps go through
  `content::local_start` → `content::resolve`, like a real local match.
- **`game.rs`**: `GameSet` order (Input → Tick → Actors → Camera → Sprites), 60 Hz fixed step
  from real time (≤ 8 ticks and a 10 ms slice per frame), `Actors` (per-frame view copies;
  stand-in wizards only for scenes with none), `cell_to_world` / `world_to_cell`. Logs
  `PhaseChanged`, `Cast` and `InputRejected` at info.
- **`world_render.rs`**: C1's upload path (dirty chunk rects → merged → `write_texture`),
  now reading cells straight from `WorldSource` in extract (no mirror copy).
- **`palette.rs`**: the material LUT (64 × 8 `Rgba8Unorm`: tones, flags/alpha/emissive/anim,
  pattern/rim kind/top style/tone count, glow, wet tint) from `materials.ron` render blocks and
  `render.ron`, plus the `WorldParams` uniform. Unknown `anim`/`pattern` names fall back safely.
- **`world.wesl`**: micro-patterns (Coarse, Planks, Panels, Ripple, Clumps), liquid tops
  (meniscus, crust, bubbles, iridescent petrol sheen), cool/warm top rim, two-row under-shadow,
  stepped inner occlusion (4 axis samples per step), tinted wet sheen, `BURNING`/`CHARGED`,
  time-only animation, procedural 3-layer parallax backdrop clamped to ≤ 20 % luminance,
  1 px `noir.ink_border` arena border.
- **`camera.rs`**: two-stage pixel pipeline. The world renders into a cell-resolution target
  (1 px = 1 cell), and a screen camera blits it scaled by `ppc` with nearest sampling, offset
  by the sub-cell remainder. Spring follow with aim look-ahead, Retreat/Chaos body framing,
  wheel zoom 1–3×, right-drag pan, `F` re-follow, integer scaling.
  `CameraRig::screen_to_world` / `screen_to_cell` are for the D2 world canvas.
- **`input.rs`**: keys/mouse → `TickInput` (A/D walk, W/Space hover, S down, mouse aim,
  1–4 wand, hold-LMB charge → cast with power, Shift overcast, Q swift, Enter end turn).
  `InputGate { pointer_captured, keys_captured }` is written by D2 in `PreUpdate`.
- **`sprites.rs`**: procedural 18×22 occultist (16×20 + 1 px player rim from `render.ron`
  `player_colors`), team pip, aimed staff with a wand-tinted 2×2 tip (brightens while
  charging), 5×5 projectile core with an ink rim.
- **`bench.rs`**, **`scripts/web-bench.mjs`**: frame-time logging; the CDP driver gained
  `--actions` (keys, mouse, wheel, focus), `--shots path@secs,…` and `--dist`.

## Decisions to review
1. **render.ron extensions** (contract 176292f): `occlusion_steps`, `under_shadow_2_pct`,
   `warm_rim`, `wet_sheen_tints`, `backdrop`; `schema::Render.pattern`.
2. **Wand tip colours** are per slot placeholders (fire, lightning, acid, arcane) until the
   client can read a wand's element.
3. **Projectile** sprite ignores `BodyKind`'s module; one look for all deliveries.
4. **Occlusion** samples 4 axis rays per step (2/5/10 px), so diagonal openings don't count.

## Open (C3 / backlog)
- Bloom/light pass at quarter res (the cell-res target is the natural input), rain masked by
  the skyline, vignette/grain post, colour-blind LUT rows, edge styles (`Runes`/`Hard`/`Soft`).
- Per-theme backdrops (`LevelMeta.theme`), the real Pixel Wardrobe skins and tombstones (A3).
- Cosmetics from `SimEvent` (particles, damage numbers, shake, hitstop).

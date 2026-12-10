# Handoff: C3 light pass, atmosphere and juice (branch `c3-light-juice`)

Author: C3 implementer (Opus). Built on C2's pipeline (`docs/handoff/c2-world-pass.md`) and
Neon's prioritised C3 list (forwarded by the PM, 2026-12-10).

## What exists (`crates/client`)

- **`post.rs`** + `light.wesl`, `blur.wesl`, `post.wesl`: the light and atmosphere pass. Plain
  cameras + `Material2d` quads, no render-graph nodes, so it runs unchanged on WebGL2.
  Camera orders: emissive −6, blur −5/−4, world −2 (moved from −1), composite −1, screen 0,
  D2's UI 10. All `Msaa::Off`.
  1. *Emissive* (camera order −6, quarter res, `bloom_downsample`): each texel averages its
     `ds × ds` cells' glow straight from the cell texture + LUT (row 4 B emissive %, row 6 glow),
     plus `BURNING`/`CHARGED` glow, ±`flicker_pct` flicker on Flicker/Crust materials (Fire,
     Ember, Lava) at `flicker_hz`, plus up to 32 cosmetic point lights from juice. The buffer
     covers the world target + 32 cells of margin so off-screen lights spill in.
  2. *Blur H / V* (orders −5, −4): separable Gaussian, σ = `bloom_radius` texels.
  3. *Composite* (order −1, **cell resolution**, into an image the size of the world target;
     C2's blit sprite shows it instead of the raw world target): world target `+ base·light·gain + light·bloom_strength·0.5`; two-layer
     diagonal rain in cell space, clipped by a per-column skyline (first solid/powder/liquid
     row, recomputed every 4th frame, uploaded as a `W×1 Rgba8Uint`), slant `angle_deg ±
     wind_deg·wind`, 1 px splash ticks on roofs; vignette ramp; per-cell film grain at 12 Hz.
  The light buffer is `Rgba8UnormSrgb` storing `light/2`: no float targets on WebGL2, and a
  linear `Rgba8Unorm` *camera* target needs `DownlevelFlags::VIEW_FORMATS`, which WebGL2 lacks
  (wgpu validation error, app quits). Keep every camera target sRGB on the web.
- **`juice.rs`**: cosmetic reactions to `SimClock::frame_events` (every event of the frame's
  ticks). Particles (ring buffer, `particle_cap`), ember ramp, 1 px shockwave ring, debris in the
  struck material's tones that settles on terrain, projectile trails, hover motes (amber in
  Retreat), stain drips, footstep/landing dust, KO poof in the seat colour; lights (explosion
  flash with `explosion_frames` decay, projectiles r12–18, active wand tip r10, eyes r4, sparks);
  damage numbers (Pixelify Sans, 1 px ink outline, kind colours, `Self` for the caster's own
  damage, 250 ms batching, rise + pop); callouts (Jacquard 12, upper centre, stacked, once per
  turn: `SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `ALCHEMICAL MASTERPIECE!`, `DOUBLE KO!`);
  diegetic `RETREAT n` countdown at the active wizard's feet; aim arc from `Sim::preview_shot`
  (2×2 dots every 4 ticks, ink outline, pulsing red + ±15° scatter brackets on Overcast);
  trauma shake (trauma² × 6 sim px, whole sim pixels, screen camera only).
- **Hitstop, render side only** (Neon; PM approved): juice sets `SimClock::hold` (25 ms heavy
  blast / CONDUCTED / Overcast, 45 ms KO / ring-out / ≥30 dmg across ≥2 wizards in a frame).
  While it is positive, `refresh_actors` keeps last frame's views, `CellFeed::hold` makes the
  extract keep accumulating dirty rects instead of uploading, and particles/text freeze. The sim
  keeps ticking on the real-time schedule; held changes land on the next frame. No sim state,
  input or tick timing is touched.
- **`world.wesl`** (C2's, small additions): P2 edge styles from `materials.ron` `edge` (LUT row
  6 A): Bedrock rune flecks (#262036, ~4 %), Soft materials break their rim (⅓ of 2 px runs off,
  rest at 60 %), Hard keeps the full rim; deep-water ripple highlights soften 25 % below the top
  3 px (Neon carry-over).
- **`config.rs`** switches (all default on): `fx=0` (everything off: exactly the C2 picture),
  `light`, `rain`, `vignette`, `grain`, `juice`, `shake=0|50|100`, `hitstop`, `flash=0`
  (reduced flash: caps explosion/KO light at `reduced_flash_max`). QA: `cast_wand=0..3` picks
  the wand for `cast_at`.
- **Contract** (on main, c624718): `RenderConsts.lighting`, `RenderConsts.juice`,
  `Rain.{wind_deg, layers, splash_pct}`; `render_ron_never_reaches_content_hash`.

## Frame times

`rustc 1.97.1`, dev wasm build (`trunk build`, opt-level as `[profile.dev]`), `scene=storm`,
`secs=5`, 1536×864, `scripts/web-bench.mjs`. Shared machine at 1-min load **24–30** (other
tracks' browser suites), so SwiftShader numbers are noisy.

| Backend | `fx=0` (C2 picture) | `fx=1` (all on) | Notes |
| :--- | :--- | :--- | :--- |
| GPU (RX 9070 XT, ANGLE/Vulkan) | 60.1 fps, dt 16.64 ms, cpu 7.07 ms | 60.1 fps, dt 16.64 ms, cpu 8.10 ms | still at 60, +1 ms CPU |
| SwiftShader | 9.4 fps, dt 106.9 ms | 6.9 fps, dt 144.1 ms | `light=0`: 124 ms; `juice=0`: 144 ms |

On SwiftShader the light passes cost ~20 ms and the cell-res composite ~17 ms; juice is noise.
The first version composited at screen resolution (153 ms); moving it to cell res saved ~9 ms.
Low-end fallback: `light=0`, or `fx=0`.

## Decisions to review

1. **Callout ownership** (agreed with D2): D2 draws no world-space juice. C3 draws the callout
   banners (screen-space `Text2d` on the screen layer) and also sends a `juice::Callout`
   message, so the HUD toast `hud.toast.callout` can take over later. D2's HUD also shows
   `hud.bar.retreat`; the diegetic `RETREAT n` complements it (Neon can drop one).
2. **Projectile/tip colours** still come from C2's per-slot placeholder `WAND_TIPS` (fire,
   lightning, acid, arcane), keyed by the wand the owner last cast. Real element colours need
   the client to read the wand's spellbook (or a `SimEvent::Cast` delivery/element field).
3. **Masterpiece rule:** ≥3 damage kinds in a turn, or ≥2 environmental kinds (not Impact /
   Backfire) with turn damage ≥ `masterpiece_dmg` (45). FLOOR GONE: a wizard grounded last frame
   within `r+4` of a blast's lower half is airborne within 0.6 s.
4. **Aim arc power:** the current charge while charging, else 100 % (a reach guide).
5. **Fonts:** `juice.rs` embeds Pixelify Sans and Jacquard 12 with `include_bytes!`; D2 probably
   does too. Share one `Fonts` resource at integration so the wasm doesn't carry them twice.
6. Composite bloom term is linear (`light · bloom_strength · 0.5`); `lighting.gain` (2.2) is how
   strongly light tints the surfaces it reaches.

## Backlog

- Lightning Arc jagged 3-frame bolt (needs the delivery module per body → spellbook lookup).
- Tombstone / epitaph on KO (A3 follow-up: sim has no tombstone yet).
- Wizard sprite upgrade (cloak folds, clasp, flipping headgear, boots, bobbing pip, shuffle):
  not started.
- `Fall` damage colour is in `render.ron` but the sim has no Fall `DamageKind`.
- Light buffer resize allocates three new targets (on window resize / zoom only).
- Material assets are mutated every frame (uniforms), which re-prepares their bind groups; cheap
  at 4 materials, but a `ShaderStorage`/uniform-buffer resource would avoid it.

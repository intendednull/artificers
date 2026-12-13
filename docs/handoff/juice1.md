# Handoff: Juice-1 — Client-Only Visual Impact, Flash & Feel Overdrive (branch `juice1-client`)

Author: Juice-1 implementer (Gemini 4 Neon). Branched off `SB-3` (`863a238`).
Scope: purely client-side presentation and stopgap explosion audio punch, tuned to the **BIG, loud, overpowered party-game spectacle** end of every dial (Rule 12) while keeping accessibility toggles (`reduced_flash`, `shake = 0`) cleanly clamped/disabled. **Zero `SIM_VERSION`, `content_hash`, or determinism changes.**

## What changed

### 1. Blast-Scaled Screen Shake & Directional Camera Kick (`camera.rs`, `juice.rs`)
- Replaced the flat `bomb_radius >= 12` threshold (which missed `blasts.ron`'s `r=11` Lobbed Bomb) with nonlinear blast-scaled trauma (`blast_trauma(radius, chain_count, is_ultimate)`), escalating across blast radius, consecutive chain-reaction detonations within `CHAIN_WINDOW_S` (`0.95 s`), and Ultimate casts (`slot >= 5`).
- Added punchy multi-harmonic high-energy trauma oscillation (`trauma^1.45 × shake_px × 2.65`, slower `0.78×` decay) pixel-aligned on `ScreenCamera`.
- Added `CameraKick` in `camera.rs`: a critically-damped directional lunge spring (`KICK_OMEGA = 13.5 rad/s`, capped at `22.0` sim cells) that kicks hard away from blast/KO centroids and along cast/Ultimate recoil without perturbing `CameraRig::center` or `screen_to_world` aiming.
- Accessibility: when `cfg.fx.shake <= 0.0`, both trauma shake and `CameraKick` are strictly zeroed; when `cfg.fx.reduced_flash == true`, kick impulse (`0.35×`) and shake amplitude (`0.38×`) are clamped down cleanly.

### 2. Hit-Stop & Presentation-Only Chain-Peak Slow-Mo (`juice.rs`, `sprites.rs`, `camera.rs`)
- Scaled render-side hit-stop (`SimClock::hold`, never alters sim ticks or online lockstep) across `30–75 ms` (`r >= 6` → `40–52 ms`, `r >= 9` bombs → `56–72 ms`, Ultimates & KOs → `75 ms`, direct heavy hits `>= 20` dmg → `34–48 ms`). Small chain pops use a `140 ms` hit-stop cooldown so multi-cell gunpowder chains crunch cleanly without stutter-freezing on every cell.
- Added `PresentationTimeScale` (`0.42–0.48×` for `360–460 ms` with a smooth `110 ms` ease-out tail) triggered on chain-reaction peaks (`>= 3` blasts in the rolling chain window), Ultimate heavy blasts, `Alchemical Masterpiece!`, multi-hits, and KOs. Consumed only by client visuals (`juice.rs` particles/rings/flashes/floaters, `sprites.rs` animation/tumble/projectile spin, `camera.rs` follow glide). Strictly disabled (`1.0×`) when `!fx.hitstop || fx.reduced_flash`.

### 3. Full-Screen / Light Flashes & Dynamic Bloom Spikes (`post.rs`, `post.wesl`, `light.wesl`, `juice.rs`)
- Added `PostImpact` resource (`flash_rgb`, `bloom_boost`, `exposure_boost`) pushed into `PostParams::impact_flash` and dynamic `shade.x`/`shade.y` in `post.rs`, decaying exponentially (`tau = 105 ms`, blazing `~180–280 ms` pulse).
- Added incandescent core bloom (`l * l * exposure * 0.48`), multiplicative exposure punch (`col * (1.0 + exposure * 0.42)`), luminance-weighted warm impact flash tint (`flash_rgb <= 0.14`), and a soft-knee highlight shoulder above `0.92` in `post.wesl` so detonations roar without washing dark skies into muddy grey/white soup.
- Raised `MAX_LIGHTS` from `32` to `48` in `post.rs` and `light.wesl`, strengthened point-light inner-core falloff (`0.88*f^2 + 0.85*f^4`), and dramatically boosted explosion (`58–128` cell radius, strength `4.2–6.0`), cast, and projectile point-light flashes.
- Strictly clamps `PostImpact` (`flash_rgb <= 0.035`, `bloom_boost <= 0.20`, `exposure_boost <= 0.08`) and point-light flashes (`<= lighting.reduced_flash_max`) when `reduced_flash == true`.

### 4. Chunky Expanding Shockwave Rings, Fireball Core Flashes & Scorch Decals (`juice.rs`)
- Upgraded `Ring` with thickness (`1.6–4.4` cells), ease-out explosive expansion, and a `MAX_RING_PIXELS = 1200` cap. Explosions emit 3–4 layered shockwaves (white-hot core ring, bright amber/elemental pressure wave, crimson blast ring, and outer golden echo wave on big blasts/chains/Ultimates).
- Added procedural `24×24` pixel-art starburst `CoreFlash` pool (`MAX_CORE_FLASHES = 40`): every explosion spawns dual counter-rotated white-gold + crimson-orange fireball bursts.
- Added procedural `32×32` ragged pixel-art `ScorchDecal` ring buffer (`MAX_SCORCHES = 72`, `Z = 2.0` above terrain and behind artificers) with overlap merging (`< 0.5 * size`) so chain blasts refresh craters cleanly without stacking opaque blobs, cooling from a `2.0 s` ember-hot rim into subtle `45 s` crater soot, cleared automatically on `match_generation` changes.

### 5. Particle Overdrive, Embers, Smoke Plumes & Debris (`juice.rs`)
- Extended `Particle` with start/end size interpolation, drag, and horizontal sway, plus a 4-stop incandescent ramp (`#FFF9E0` prepended onto `render.ron`'s `ember_ramp`).
- Explosions now emit: `42–96` chunky fireball sparks (`size 2.4..4.3 -> 1.0`), `18–38` long-lived drifting glowing embers (`1.4–2.8 s`), `18–28` elemental accent sparks, `20`-point terrain debris chunk sprays (`size 3.2 -> 2.0`), and `16–34` billowing rising smoke plumes (`size 3.6 -> 7.6`).
- Strictly bounded pools: particle ring buffer capped at `MAX_PARTICLE_CAP = 1536` (respecting smaller test caps), rings `<= 1200`, scorches `<= 72`, core flashes `<= 40`.

### 6. Cast Flares & Juicy Projectile Trails (`juice.rs`, `sprites.rs`)
- `SimEvent::Cast` uses the exact `aim` binary angle for directional muzzle flare cones (`24` sparks normal / `48` Ultimate), starburst core flash, chunky tip ring, cast point-light, bloom micro-pulse, and recoil kick.
- Ultimate casts (`slot >= 5`) trigger golden-crimson triple runic shockwaves, sunburst particles, heavy bloom spike (`1.45`), hard recoil kick (`9.5` cells), `52 ms` hitstop, and the `"ULTIMATE!"` callout banner.
- `sprites.rs` flares the staff tip up to `3.0×` (`4.2×` Ultimate) during cast punch and adds a pulsing `19×19` radial `ProjectileGlow` halo behind every projectile in flight.
- Projectile trails in `juice.rs::emit` emit thick glowing elemental ribbons (`size 2.8–3.4 -> 0.9`), dual shedding sparks/droplets per frame, and billowing smoke puffs on bombs/canisters.

### 7. Popping Damage Numbers & Visible Knockback Tumble (`juice.rs`, `sprites.rs`)
- Damage numbers use an elastic damped overshoot curve (`damage_pop_scale`, peaking at `~1.92×` base scale), higher upward arc + apex hang (`damage_rise_curve`), horizontal arc spread, bolder ink outline, and tiers: normal (`1.22×`), big hits (`>= 25` gold `!` at `1.60×`), `Self-Own!` crimson, and lethal `KO!` crimson-gold at `1.82×`.
- Added `TumbleState` in `sprites.rs`: knocked-back Artificers launched airborne above `|vx| + |vy| >= 460` (`Fx`, or `>= 300` while hurt) visibly cartwheel-spin (`12–26 rad/s`) in the launch direction and snap cleanly upright on landing or hovering (client visual rotation only; `TeamPip` counter-rotates upright).

### 8. Stopgap Explosion Audio Punch (`content/audio.ron`)
- Boosted deep sub-bass (`85–105 Hz -> 20 Hz`, `+3.5 dB`), mid-low impact thump, saturated crack (`drive_pct: 90`), thunderous `920 ms` brown-noise cellar rumble tails, and falling debris grit on `gunpowder`, `gas_flash`, `slime_flux`, `impact`, `cast`, and `ko_bell` (matching director voice `len` values).
- All patch and event names remain unchanged for the incoming MOSS SFX bank. Untouched: `rain`, `cellar_wind`, `drone_menu`, `match_pulse`, `sd_bed`, `chord_swell`, `sting_victory`, `sting_defeat`.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from flake).

- `cargo fmt --all --check` → pass (0 diffs).
- `cargo clippy -p client --all-targets -j 3 -- -D warnings` → pass (0 warnings).
- `cargo test -p client -j 3` → **69 passed, 0 failed** (including new unit tests: `camera_kick_lunges_and_springs_back_to_zero`, `blast_trauma_and_kick_scale_nonlinearly_with_radius_chains_and_ultimates`, `reduced_flash_clamps_screen_flash_bloom_and_hitstop`, `presentation_slow_mo_dilates_and_recovers_and_respects_disable`, `scorch_and_particle_pools_stay_bounded_under_heavy_chains`, `damage_pop_punches_above_base_scale_and_settles`, and `knockback_tumble_spins_in_air_and_lands_upright`).
- `cargo test -p audio -j 3` → **26 passed, 0 failed** (`director` 23/23 + `shipped` 3/3; verifies all edited `content/audio.ron` patches parse, match director patch table, and stay within voice caps).
- `trunk build` → success (`dist/` updated).
- `node scripts/ui-walk.mjs tests/ui/suite_a_title_settings.json tests/ui/suite_b_lobby.json tests/ui/suite_c_spellforge.json tests/ui/suite_d_world_canvas.json tests/ui/suite_e_wardrobe.json tests/ui/suite_f_match_hud.json` (1280×720, `--mute-audio`):
  - Suite A (49 steps), Suite B (253 steps), Suite C (188 steps), Suite D (109 steps), Suite E (81 steps), Suite F (132 steps): **all 6 passed**.
  - UI-2 coverage: visible 350/350 (100%), activated 247/247 (100%), 29 exempt.
  - UI-8 layout findings: **0**.
  - UI-10 console errors: **0**.
- Visual before/after verification (`863a238` vs `juice1-client`) captured in headless Chromium (`--mute-audio`, 1280×720) across Brimstone Mortar blast and Napalm Brush chain-reaction + Ultimate cast sequences; inspected frame-by-frame to confirm dramatic visual impact while preserving arena readability.
- Determinism & scope: zero changes to `crates/sim`, `crates/content`, `crates/proto`, `crates/net`, `crates/agent`, `crates/ui`, `crates/client/src/play.rs`, `SIM_VERSION`, or `content_hash`.

# Projectile rendering · 14 December 2026

The busy volley created **69% fewer WebGL buffers** after moving the
pulsing halos into a single textured mesh. The first visible frame of a
projectile now uses its real position. Previously a freshly spawned sprite
spent a frame at world origin waiting for the next sync.

## Comparison

The baseline was 84fd156. Both Trunk development builds used rustc 1.97.1
and SIM 19. The same isolated Chrome host ran them in order A, B, B, A
at 960 × 540 with SwiftShader. Each session loaded a fresh profile,
equipped Cluster Nova, Bouncy and Rune Mine through the spell preview
and fired in Trial Lab. The test held simulation time at ticks 8, 9, 12
and 24. Rendering and animation kept running. At each checkpoint the
test allowed five warmup frames, then took 30 frames with draws. Entries
are mean work per rendered frame over two runs for each build.

| Five-shot casts | Draws before / after | 144-byte uploads before / after | Buffers created before / after | Mean callback ms before / after |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 66.0 / 66.0 | 1.15 / 1.15 | 4.32 / 4.33 | 8.31 / 8.38 |
| 1 | 68.0 / 68.0 | 2.37 / 1.39 | 6.37 / 6.39 | 7.68 / 8.36 |
| 4 | 78.2 / 74.5 | 5.19 / 1.29 | 9.19 / 6.29 | 8.28 / 7.65 |
| 16 | 113.2 / 104.5 | 15.70 / 1.17 | 19.70 / 6.17 | 8.75 / 8.18 |

This measures a very dense burst. A single cast had comparable draw and
buffer counts and a slightly slower mean callback. With two runs and
software rendering, the timing variation is too large to infer device
frame rates or claim a general memory improvement. The end-of-test WASM
heap readings overlapped. Both images kept the bright halo and trail.
In a separate 800 × 360 touch duel, the rendered Gale Saw crossed the
screen from its caster, at 25° and 55% power, then dealt 28 damage.

## Reproduce

Serve each built directory on a loopback origin. From the project flake,
run the same script against each origin and use a separate output folder
for each pass.

```sh
TARGET_ORIGIN=http://127.0.0.1:8201 VOLLEYS=only LABEL=sample OUT_DIR=tests/out/volleys node scripts/perf-chaos.mjs
```

Use `VOLLEYS=1` to also run the normal free-running chaos checks. The
fixed-tick test expects builds with single-spell links. The browser uses
a temporary profile and muted audio. The generated JSON contains a
`volleys` array and the final frame is saved separately.

## Regression checks

- The actual Bevy pipeline is exercised with 1 to 256 projectiles, removals,
  two empty frames and a fresh volley. Only one material and one mesh are
  retained by the layer. Zero quads produce no visible pixels.
- Sparse body IDs and reused IDs across matches retain the correct position,
  animation age, colour and shape. A new match also clears the old cast stages.
- Idle equipment reuses its nested storage. A book edited within the same
  match still refreshes in the actor view. No gameplay or wire changes.

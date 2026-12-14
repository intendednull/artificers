# Match terrain uploads

The title scene is 512×288. A player can import smaller and larger maps. The previous renderer allocated the cell texture, its mesh and the skyline at startup and kept using that width when it packed rows from a different map. The cell array, upload stride, mesh, light pass and rain strip now switch together. A change of dimensions also discards any queued rectangles from the previous world.

## What changes between frames

A running match drains the simulation's render-only dirty rectangles after the last tick of a frame. Retain them while catching up. Copy only the flagged rows, or use one contiguous copy when more than half of the chunks changed. The clipping of the final row comes from the simulation, which matters for 768×432.

A clone of the client's room driver invalidates its local renderer cache. Only a restored clone reaches the screen. That first frame repaints the whole board even if the incoming checkpoint has zero dirty chunks and the tick number is unchanged. New rooms, replay seeks, sandbox resets and snapshot joins start a new view. Rendering never changes a gameplay hash.

## Local comparison

Toolchain was rustc 1.97.1 (8bab26f4f 2026-07-14), native test profile from the flake. One low-priority build job. Each value is the median time per frame in nanoseconds from seven batches of 200 updates. The single-cell case alternates Fire and Sand at a fixed point. The idle case advances no simulation ticks. Both include refreshing the actor views and keeping the cell shadow current. The baseline was 3f5696b with the same test driver using the old sync signature.

| Arena | Idle before | Idle after | One edit before | One edit after |
| --- | ---: | ---: | ---: | ---: |
| 512×288 | 161,176 | 172 | 162,660 | 510 |
| 768×432 | 356,918 | 186 | 399,992 | 417 |
| 1024×576 | 739,788 | 431 | 708,078 | 626 |

These times isolate the CPU copy step. They exclude simulation work, geometry changes, browser scheduling, GPU writes, compositing and effects, so they cannot predict an in-game frame rate.

Run the manual comparison inside the flake.

```sh
cargo test -p client --locked --offline time_match_sync -- --ignored --nocapture
```

## Regression checks

The regular tests cover all four sizes including 256×160, an active falling-sand scene rendered once every seven ticks, a restored same-tick world, and a switch from a held large frame to a small one. Tests check the actual Bevy texture and material handles. The replay test creates custom recordings for all three non-default sizes. Set REPLAY_FIXTURE_DIR to an existing scratch directory when running replay_custom_sizes_preserve_pixels_and_turn_hashes to keep the recordings for a browser test. In a built game, run `node scripts/ui-walk.mjs --replay --replay-dir DIR` with that directory. Add `--mobile --size 800x360` to use real browser touch events on the compact viewport.

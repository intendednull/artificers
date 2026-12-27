# Replaying a Live Trial

Measurement branch only. The recorded input is the work the watcher must do, including hash checkpoints. No bot decisions are made during playback. All recordings use six Tactical seats, normal health and the normal Sudden Death clock. The map rotates through built-in maps with at least six spawns. The two book sets rotate through round four and through the starter list. A separate `late` group has two idle seats for one minute. Leave it out of length statistics.

## Reproduce

For the native fixtures use the Simulations workflow with example `watch_replay`, arguments `{from} {count}`, from 5200, count 65, two runners. Or prepare the same input locally in an empty results directory.

```bash
mkdir -p results/files-00
JSON=results/files-00 cargo run --release -p harness --example watch_replay -- 5200 65 > results/all.txt
```

Each `trial` line gives the book set, seed, map, width, ticks to finish, whether Sudden Death triggered, and total bytes across all encoded log frames. Divide ticks by 60. Browser measurement takes the extracted results directory including `all.txt`.

```bash
rustc --version
cargo build --profile web -p harness --example watch_replay --target wasm32-unknown-unknown
node scripts/watch-replay.mjs results starters-5221 league-5221 league-5212 league-5263 league-5242
```

Use the project's headless shell for Rust and browser shell for Node. The browser runs the compiled WebAssembly directly, without wasm-opt. Chromium throttling rates 1 and 4 run in sequence. The first 240 ticks warm each case. An untimed local recording supplies the map and bundles. Each measured run rebuilds the sim, steps a seatless Lockstep through each bundle in order, and verifies the final state hash against the native recording.

`init` is setup in ms. `seconds` is wall time for a fixed history, `cpu` the sum of wall times inside replay slices in seconds. `moving` is when the player reaches an initially given backlog that continues growing at 60 ticks/s, sampled at frame boundaries. Missing means the recording ended first. Playback uses animation frames, up to 128 ticks per frame and three quarters of the last frame interval (12–120 ms). The benchmark excludes network transfer, UI, the match scorecard, graphics and sound. These are estimates for a page that suppresses presentation during replay. CPU throttling does not reproduce physical phone hardware.

For retention cost, sample the change in process RSS across six histories. Run each point in a fresh process. Each bundle has six input streams. Compare repeated input against all six seats changing input every tick.

```bash
for seconds in 180 260 300; do
  for runs in 1 2; do
    SECONDS_IN_RING=$seconds RUNS=$runs cargo test --release -p proto --lib replay_ring_rss -- --ignored --nocapture
  done
done
```

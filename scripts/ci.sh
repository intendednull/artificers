#!/usr/bin/env bash
# Local CI (tech §6, §7 U0). Runs from any shell: re-enters the flake's default dev shell if it
# is not already inside one.
#
#   scripts/ci.sh                    full run
#   CI_WEB_RELEASE=1 scripts/ci.sh   wasm client with the shipped [profile.web] (slow: fat LTO)
#   CI_JOBS=4 scripts/ci.sh          cargo parallelism (default 8; shared box, keep load < ~12)
#   CI_HEADLESS=1 scripts/ci.sh      skip everything that builds Bevy (native client clippy, trunk):
#                                    the default for tracks that don't touch `client`; the PM runs
#                                    the full CI at merge time
#
# Steps: fmt, dependency table, wasm-bindgen pin, clippy -D warnings (workspace incl. native
# client, plus optional harness/net features; net on wasm32), nextest + doctests on the headless
# crates, nextest on the native client (full mode), wasm client build (trunk), the P2P two-tab
# browser proof (full mode), INV-2 cross-target determinism (native vs wasm32-wasip1 under
# wasmtime), the league scripts.
set -euo pipefail
cd "$(dirname "$0")/.."

need=trunk shell=
[[ -n ${CI_HEADLESS:-} ]] && need=wasmtime shell=.#headless
if [[ -z ${IN_NIX_SHELL:-} ]] || ! command -v "$need" >/dev/null; then
  exec nix develop $shell --command "$0" "$@"
fi

export CARGO_BUILD_JOBS=${CI_JOBS:-8}
# No network update check from trunk; the toolchain is pinned by the flake.
export TRUNK_SKIP_VERSION_CHECK=true
# Speaker safety (AGENTS rule 4, native-spec §3.1): CI never opens an audio device.
export ARTIFICERS_NO_AUDIO=1
HEADLESS=(-p sim -p content -p proto -p net -p agent -p ui -p harness -p relay -p audio)

step() { printf '\n=== %s\n' "$*"; }
load=$(cut -d' ' -f1 /proc/loadavg)
echo "ci: $(rustc --version); jobs=$CARGO_BUILD_JOBS; 1-min load=$load"
if awk -v l="$load" 'BEGIN { exit !(l > 12) }'; then
  echo "ci: WARNING: load is above 12 on a shared machine; consider CI_JOBS=4 or waiting" >&2
fi

step "fmt"
cargo fmt --all --check

step "dependency table (tech §1)"
scripts/check-deps.sh

step "licenses and third-party notices (rule 10)"
scripts/license-audit.sh --check

step "deploy stage is readable by every user (issue #10)"
scripts/test-stage-files.sh

if [[ -n ${CI_HEADLESS:-} ]]; then
  step "clippy -D warnings (headless crates; CI_HEADLESS skips client and trunk)"
  cargo clippy "${HEADLESS[@]}" -p audio --all-targets -- -D warnings
  cargo clippy -p harness -p net --all-features --all-targets -- -D warnings
else
  step "wasm-bindgen pin (tech §6)"
  scripts/check-wasm-bindgen.sh

  step "browser storage, phone input, walker controls and audio cache"
  node scripts/test-party-storage.mjs
  node scripts/test-shell-kb.mjs
  node scripts/test-lifecycle.mjs
  node --test scripts/test-full-suites.mjs
  node --test scripts/test-walk-input.mjs
  node --test scripts/test-create-retry.mjs
  node --test scripts/test-own-body.mjs
  node scripts/test-audio-cache.mjs
  node --test scripts/test-music-pieces.mjs
  node scripts/test-clip-playback.mjs

  step "clippy -D warnings (workspace, native client included)"
  cargo clippy --workspace --all-targets -- -D warnings
  cargo clippy -p harness -p net --all-features --all-targets -- -D warnings
fi

step "clippy -D warnings (net on wasm32: WsWeb, RtcWeb, P2pHost, the p2p_proof example)"
cargo clippy -p net --target wasm32-unknown-unknown --all-targets -- -D warnings

step "tests (headless crates)"
cargo nextest run "${HEADLESS[@]}"
# The league runner and the other harness examples have tests of their own.
cargo nextest run -p harness --examples
cargo test --doc "${HEADLESS[@]}"
# WsNative wss:// (rustls) only builds with the feature; the relay never enables it.
cargo nextest run -p net --features wss
# artificers-cli join / artificers-cli host over real relay processes (I2c): the tests spawn target/debug/relay.
cargo build -q -p relay
cargo nextest run -p harness --features online -E 'binary(join_e2e)'

if [[ -z ${CI_HEADLESS:-} ]]; then
  step "tests (native client: view, services, local match end to end)"
  cargo nextest run -p client

  step "wasm client (trunk)"
  if [[ -n ${CI_WEB_RELEASE:-} ]]; then
    trunk build --release --cargo-profile web
    scripts/check-wasm-size.sh dist/*.wasm
  else
    trunk build
  fi
  ls -l dist/*.wasm

  step "P2P fallback: two Chromium tabs, copy-paste WebRTC handshake, lockstep match (tech §4.6)"
  scripts/p2p-proof.sh
else
  step "P2P browser proof skipped (CI_HEADLESS: needs the full shell; run scripts/p2p-proof.sh)"
fi

step "INV-2: native vs wasm32-wasip1 (wasmtime)"
tgt=${CARGO_TARGET_DIR:-target}
cargo build -q -p harness --bin artificers-cli
cargo build -q -p harness --bin artificers-cli --target wasm32-wasip1
for seed in 1 7 42; do
  native=$("$tgt/debug/artificers-cli" hash-trail --seed "$seed" --ticks 1200 --every 60)
  wasm=$(wasmtime run "$tgt/wasm32-wasip1/debug/artificers-cli.wasm" hash-trail --seed "$seed" --ticks 1200 --every 60)
  if [[ "$native" != "$wasm" ]]; then
    echo "INV-2 FAILED for seed $seed:" >&2
    diff <(echo "$native") <(echo "$wasm") >&2 || true
    exit 1
  fi
  echo "seed $seed: $(wc -l <<<"$native") samples identical, final $(tail -1 <<<"$native")"
done

# The golden replay corpus (tech §5.5): real matches on the shipped content and starter maps.
# Native must reproduce each stored trail (INV-1 across builds; re-record with
# `artificers-cli replay record-corpus tests/replays` when SIM_VERSION is bumped) and wasm must match native.
"$tgt/debug/artificers-cli" replay verify tests/replays/*.json
for f in tests/replays/*.json; do
  native=$("$tgt/debug/artificers-cli" replay trail "$f")
  wasm=$(wasmtime run --dir=. "$tgt/wasm32-wasip1/debug/artificers-cli.wasm" replay trail "$f")
  if [[ "$native" != "$wasm" ]]; then
    echo "INV-2 FAILED for $f:" >&2
    diff <(echo "$native") <(echo "$wasm") >&2 || true
    exit 1
  fi
  echo "$f: $(wc -l <<<"$native") samples identical, final $(tail -1 <<<"$native")"
done

step "league scripts: briefs, checker, handout and result labels"
# Only links the example: the step above has already built its crates.
cargo build -q -p harness --example league
LEAGUE_RUNNER=$(realpath "$tgt/debug/examples/league") node --test scripts/test-league-pilots.mjs scripts/test-league-logs.mjs

step "Live Trial: a draining map ends with no inputs on native and WASI"
# Let all four seats rely on fallback placement. On this map lava can
# leave through the floor after the final rise, even if nobody moves.
idle=(live --map gallows_bridges --seed 17 --seats pass,pass,pass,pass --max-ticks 27000)
native=$("$tgt/debug/artificers-cli" "${idle[@]}")
wasm=$(wasmtime run "$tgt/wasm32-wasip1/debug/artificers-cli.wasm" "${idle[@]}")
if [[ "$native" != "$wasm" ]]; then
  echo "Live Trial endgame diverged across targets" >&2
  diff <(echo "$native") <(echo "$wasm") >&2 || true
  exit 1
fi
echo "Live Trial: $(grep -cE '^[0-9]+ ' <<<"$native") checkpoints identical, final $(tail -1 <<<"$native")"

step "element map: generated rules, current workshop plumes and replay parity"
cargo run -q -p harness --example reaction_map -- --check

step "ci: all green"

#!/usr/bin/env bash
# run.sh OUT MAP: the seats on out/dist and out/relay, then hint.py. In the flake's browser shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(mkdir -p "$1" && cd "$1" && pwd)
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
node scripts/qa-seat.mjs --seat "host=$out/host@1280x720" --seat "nina=$out/nina@360x800" --cold nina >"$out/seats.log" 2>&1 & seats=$!
trap 'kill $seats $display 2>/dev/null || true' EXIT
for _ in $(seq 150); do grep -q 'qa-seat: ready' "$out/seats.log" && break; kill -0 $seats || { cat "$out/seats.log"; exit 1; }; sleep 2; done
MAP=$2 timeout 900 python3 -u scripts/hint-pictures/hint.py "$out"

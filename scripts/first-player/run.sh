#!/usr/bin/env bash
# run.sh OUT STORY: one story with two seats, or four to watch on out/dist and out/relay. In the flake's browser shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
story=$2 out=$(mkdir -p "$1" && cd "$1" && pwd)
[[ -f scripts/first-player/visit.py ]] || { echo "no story $story"; exit 2; }
unset RELAY_ORIGIN
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
size=1280x720
if [[ $story == phone ]]; then size=667x375; fi
if [[ $story == wide ]]; then size=844x390; fi
if [[ $story == small ]]; then size=568x320; fi
if [[ $story == cut ]]; then size=640x360; fi
node scripts/qa-seat.mjs --seat "visitor=$out/visitor@$size" --cold visitor >"$out/seats.log" 2>&1 & seats=$!
trap 'kill $seats $display 2>/dev/null || true' EXIT
for _ in $(seq 150); do grep -q 'qa-seat: ready' "$out/seats.log" && break; kill -0 $seats || { cat "$out/seats.log"; exit 1; }; sleep 2; done
timeout 3000 python3 -u "scripts/first-player/visit.py" "$out" "$story"

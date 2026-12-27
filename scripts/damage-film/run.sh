#!/usr/bin/env bash
# run.sh OUT STORY: one story on out/dist and out/relay. In the flake's browser shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
story=$2 out=$(mkdir -p "$1" && cd "$1" && pwd)
script=$story
case "$story" in quiet|phone) script=practice;; esac
[[ -f scripts/damage-film/$script.py ]] || { echo "no story $story"; exit 2; }
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
seatspec=(--seat "host=$out/host@1280x720")
case "$story" in
    phone) seatspec=(--seat "host=$out/host@844x390");;
    feet|cards) seatspec=(--seat "host=$out/host@667x375");;
    live) seatspec+=(--seat "nina=$out/nina@360x800" --cold nina);;
esac
node scripts/qa-seat.mjs --step-timeout 100 "${seatspec[@]}" >"$out/seats.log" 2>&1 & seats=$!
trap 'kill $seats $display 2>/dev/null || true' EXIT
for _ in $(seq 150); do grep -q 'qa-seat: ready' "$out/seats.log" && break; kill -0 $seats || { cat "$out/seats.log"; exit 1; }; sleep 2; done
timeout 2400 python3 -u "scripts/damage-film/$script.py" "$out" "$story"

#!/usr/bin/env bash
# run.sh OUT DEVICE: minutes.py with one seat on out/dist and out/relay. In the flake's browser shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
device=$2 out=$(mkdir -p "$1" && cd "$1" && pwd)
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
case $device in desktop|glimpse) size=1280x720;; phone) size=800x360;; *) size=568x320;; esac
node scripts/qa-seat.mjs --seat "visitor=$out/visitor@$size" --cold visitor >"$out/seats.log" 2>&1 & seats=$!
trap 'kill $seats $display 2>/dev/null || true' EXIT
for _ in $(seq 150); do grep -q 'qa-seat: ready' "$out/seats.log" && break; kill -0 $seats || { cat "$out/seats.log"; exit 1; }; sleep 2; done
timeout 900 python3 -u scripts/first-player/$(case $device in glimpse|practice) echo $device;; *) echo minutes;; esac).py "$out" "$device"

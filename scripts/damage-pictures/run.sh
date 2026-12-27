#!/usr/bin/env bash
# run.sh OUT: three browser sizes on the same web build.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(mkdir -p "$1" && cd "$1" && pwd)
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
trap 'kill $display 2>/dev/null || true' EXIT
for spec in host@1280x720 wide@844x390 small@667x375; do
  name=${spec%@*}
  log="$out/$name.log"
  node scripts/qa-seat.mjs --step-timeout 120 --seat "$name=$out/$spec" >"$log" 2>&1 & seats=$!
  trap 'kill $seats $display 2>/dev/null || true' EXIT
  for _ in $(seq 150); do grep -q 'qa-seat: ready' "$log" && break; kill -0 $seats || { cat "$log"; exit 1; }; sleep 2; done
  timeout 540 python3 -u scripts/damage-pictures/pictures.py "$out" "$name"
  wait "$seats"
  trap 'kill $display 2>/dev/null || true' EXIT
  sleep 2
done

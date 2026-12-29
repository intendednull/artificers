#!/usr/bin/env bash
set -euo pipefail
out=$PWD/films
mkdir -p "$out"
export ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:89 STORM_WALK=1
"$XVFB" :89 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 &
sleep 2
cd candidate
mkdir -p "$out/host/pics"
# Let the storm settle the game after the two peers have tested respawning.
sed -i "/^    await host.click('btn.lobby.add_bot');$/d; /^    await until(guest, 'bot seat', 10/d" scripts/p2p-e2e.mjs
node scripts/ui-walk.mjs --dist ../out/dist --p2p --live --shots "$out/p2p" | grep -E 'reached the storm|frames/s|live_hash|^pass|^FAIL|console errors' | tee "$out/host/play.log"
cp "$out"/p2p/{storm*,07-p2p-post*}.png "$out/host/pics/"

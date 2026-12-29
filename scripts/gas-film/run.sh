#!/usr/bin/env bash
set -eu
export DISPLAY=:88 LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=4
"$XVFB" :88 -screen 0 1600x1000x24 -nolisten tcp &
sleep 2
sed -e '/^    let st, turn =/r scripts/gas-film/film.js' scripts/perf-match.mjs > film.mjs
for map in 'The Powder Mill' 'Crystal Conduit'; do
  for size in 1280x720 667x375 640x360; do
    timeout 200 node film.mjs --dist out/dist --style turns --seats 6 --size "$size" --profile 0 --map "$map" --out "pictures/${map%% *}-$size"
  done
done

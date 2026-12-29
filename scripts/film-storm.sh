#!/usr/bin/env bash
set -eu
mkdir -p pictures
failed=0
walk=(node scripts/ui-walk.mjs --dist out/dist)
phone=(--mobile --size 640x360)
case "$FILM" in
 warnings)
   STORM_TRAIL=out/native.json "${walk[@]}" --storm "${phone[@]}" --shots pictures/gallows || failed=1
   STORM_TURNS=1 "${walk[@]}" --storm "${phone[@]}" --shots pictures/turns || failed=1
   STORM_MAP='The Powder Mill' "${walk[@]}" --storm "${phone[@]}" --shots pictures/mill || failed=1
   STORM_MAP='Volcanic Forge' "${walk[@]}" --storm --shots pictures/forge || failed=1
   ;;
 peers)
   "${walk[@]}" --p2p --live || failed=1
   "${walk[@]}" --e2e --live || failed=1
   ;;
 watcher)
   "${walk[@]}" --watching --live --shots pictures/watcher || failed=1
   ;;
 cost)
   for mode in storm tide; do
      enabled=1
      if [ "$mode" = tide ]; then enabled=0; fi
      STORM_WALK=$enabled node scripts/perf-match.mjs --dist out/dist --seats 6 --size 640x360 --slow 6 --profile 0 --max 360 --out "pictures/$mode" || failed=1
   done
   ;;
esac
exit "$failed"

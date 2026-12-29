#!/usr/bin/env bash
set -eu
failed=0
for experiment in old-storm new-storm new-tide old-tide; do
    build=${experiment%-*}
    weather=0
    if [[ $experiment == *-storm ]]; then weather=1; fi
    echo "$experiment"
    STORM_WALK=$weather node scripts/perf-match.mjs --dist "$build/dist" --seats 6 --size 640x360 --slow 6 --profile 0 --max 340 --out "pictures/$experiment" || failed=1
done
for build in old new; do
    STORM_MAP='The Powder Mill' node scripts/ui-walk.mjs --storm --mobile --size 640x360 --dist "$build/dist" --shots "pictures/$build-warnings" || failed=1
done
exit "$failed"

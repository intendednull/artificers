#!/usr/bin/env bash
set -eu
failed=0
for pair in 1-base 1-small 1-hot 1-mixed 2-mixed 2-hot 2-small 2-base 3-small 3-base 3-mixed 3-hot; do
    echo "$pair"
    node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 105 --out "pictures/$pair" --dist "pages/page-${pair#*-}" || failed=1
done
exit "$failed"

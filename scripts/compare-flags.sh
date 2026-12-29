#!/usr/bin/env bash
set -eu
failed=0
for pair in \
  1-base 1-cold_z 1-deps_z_hot_s 1-root_z_hot_s \
  2-root_z_hot_s 2-deps_z_hot_s 2-cold_z 2-base \
  3-deps_z_hot_s 3-base 3-root_z_hot_s 3-cold_z; do
    echo "$pair"
    node scripts/perf-match.mjs --size 640x360 --seats 6 --slow 6 --profile 0 --max 105 --out "pictures/$pair" --dist "pages/page-${pair#*-}" || failed=1
done
exit "$failed"

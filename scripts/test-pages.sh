#!/usr/bin/env bash
# The page's own scripts and those that drive it, without a browser. Needs node.
set -euo pipefail
cd "$(dirname "$0")/.."
for t in party-storage seat-lock shell-kb lifecycle audio-cache clip-playback export-parts; do node "scripts/test-$t.mjs"; done
node --test scripts/test-{full-suites,walk-input,create-retry,own-body,music-pieces,simulations}.mjs

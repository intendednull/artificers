#!/usr/bin/env bash
# Enforces the brotli-compressed release WASM size budget (Fable mobile ruling §7.6 item 5).
#
#   scripts/check-wasm-size.sh dist/client-*.wasm
#
# If a sibling `.wasm.br` exists it is measured directly; otherwise brotli -q 11 compresses a
# temporary copy so the caller's dist/ stays clean.
set -euo pipefail

# Budget is a ratchet set just above the release brotli build (mobile-spec §7.6 item 5): raise it
# when named features explain the growth, and record old size, new size and cause here. The PM may
# raise it up to 6,000,000 B; above that a size unit reports first; 8 MB is the hard limit (tech §2.9).
# History:
#   5,000,000 B  first budget (~4.79 MB build, ~208 KB headroom).
#   5,250,000 B  2026-12-13: 4,940,662 B at SIM 16 -> 5,020,306 B at batch 2 (Items-2 Anvil painter,
#                Fix-CombatStats / Fix-RematchCD / Fix-CustomMap UI); ~230 KB headroom (Fable ruling).
#   5,500,000 B  2026-12-14: 5,020,306 B -> 5,232,455 B at v30 (17.5 KB headroom left) from SIM 17-19
#                (Terrain-Flux polish, astra-weave, rune redesign + 54-rune alphabet), Replay-2 viewer + M1
#                decode budget, Wardrobe atelier/inks, cast guides, perf inspector; raised by the PM ahead
#                of guest saves (astra-backup) and astra-pairs; ~267 KB headroom. Size-1 (ui_picking
#                removal ~289 KB, opt-level z vs s) remains the way to win it back.
#   5,600,000 B  2026-12-20: 5,232,455 B -> 5,491,596 B for deployed SIM 27 -> 5,497,061 B
#                for the SIM 28 local release check (2,939 B left). Includes the emitter workshop,
#                custom stamps, shared gas/liquid art, tuning controls, lessons and book conversion.
#                Allow for the final line flashes, sticky charges, sensors and Split controls.
#   5,750,000 B  2026-12-21: deployed SIM 32 at 5,580,061 B -> 5,603,499 B in the local
#                SIM 33 release build (rustc 1.97.1). Adds Carry, Warp, chained landing
#                guides, swept Ball tracers, expanded enhancement ranges, 27 selectable
#                comparisons and the map capacity warning. 146,501 B remain.
BUDGET_BYTES=${WASM_BR_BUDGET_BYTES:-5750000}

if [[ $# -ne 1 || ! -f $1 ]]; then
  echo "usage: $0 <path-to-release.wasm>" >&2
  exit 2
fi

wasm=$1
# `crates/client/build.rs` keeps the linker from running all start-up code on every call from the page.
if grep -aq command_export "$wasm"; then
  echo "wasm: FAILED: start-up code runs on every call from the page (see crates/client/build.rs)" >&2
  exit 1
fi
raw_bytes=$(stat -c %s "$wasm")
tmp=
trap '[[ -n $tmp ]] && rm -f "$tmp"' EXIT

if [[ -f "$wasm.br" ]]; then
  br="$wasm.br"
else
  tmp=$(mktemp --suffix=.wasm.br)
  brotli -q 11 -c "$wasm" > "$tmp"
  br="$tmp"
fi

br_bytes=$(stat -c %s "$br")
raw_mb=$(awk -v b="$raw_bytes" 'BEGIN { printf "%.2f", b / 1048576 }')
br_mb=$(awk -v b="$br_bytes" 'BEGIN { printf "%.2f", b / 1048576 }')
budget_mb=$(awk -v b="$BUDGET_BYTES" 'BEGIN { printf "%.2f", b / 1048576 }')

echo "wasm-size: $(basename "$wasm") raw=${raw_bytes} B (${raw_mb} MiB), brotli=${br_bytes} B (${br_mb} MiB), budget=${BUDGET_BYTES} B (${budget_mb} MiB)"

if (( br_bytes > BUDGET_BYTES )); then
  over=$(( br_bytes - BUDGET_BYTES ))
  echo "wasm-size: FAILED: brotli wasm exceeds budget by ${over} bytes" >&2
  exit 1
fi
echo "wasm-size: ok ($(( BUDGET_BYTES - br_bytes )) bytes headroom)"

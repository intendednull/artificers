#!/usr/bin/env bash
# Enforces the brotli-compressed release WASM size budget (Fable mobile ruling §7.6 item 5).
#
#   scripts/check-wasm-size.sh dist/client-*.wasm
#
# If a sibling `.wasm.br` exists it is measured directly; otherwise brotli -q 11 compresses a
# temporary copy so the caller's dist/ stays clean.
set -euo pipefail

# Budget set just above the release brotli build (~4.79 MB / 4.57 MiB; ~208 KB headroom,
# within tech §2.9 <= 5 MB target). Override with WASM_BR_BUDGET_BYTES if needed.
BUDGET_BYTES=${WASM_BR_BUDGET_BYTES:-5000000}

if [[ $# -ne 1 || ! -f $1 ]]; then
  echo "usage: $0 <path-to-release.wasm>" >&2
  exit 2
fi

wasm=$1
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

#!/usr/bin/env bash
# Two relay processes and the fly-replay dev proxy on localhost (tech §4.5 local verification).
#
#   scripts/relay-local.sh           run until Ctrl-C; open http://127.0.0.1:18080/
#   scripts/relay-local.sh --smoke   start, check routing with curl, stop
#
# Machine m-a: public 18081, internal 18091.  Machine m-b: public 18082, internal 18092.
# Proxy: 18080, round-robin over both, following fly-replay like Fly Proxy.
# Serve the requested local Trunk build. Default to dist/. RELAY_BIN is a finished relay to run.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${IN_NIX_SHELL:-} ]]; then exec nix develop .#headless --command "$0" "$@"; fi

if [[ -z ${RELAY_BIN:-} ]]; then cargo build -q -j "${CI_JOBS:-4}" -p relay; fi
bin=${RELAY_BIN:-${CARGO_TARGET_DIR:-target}/debug/relay}
static_dir=${RELAY_STATIC_DIR:-dist}
pids=()
cleanup() { kill "${pids[@]}" 2>/dev/null || true; wait 2>/dev/null || true; }
trap cleanup EXIT

RELAY_MACHINE_ID=m-a RELAY_ADDR=127.0.0.1:18081 RELAY_INTERNAL_ADDR=127.0.0.1:18091 \
  RELAY_SIBLINGS=127.0.0.1:18092 RELAY_STATIC_DIR="$static_dir" "$bin" & pids+=($!)
RELAY_MACHINE_ID=m-b RELAY_ADDR=127.0.0.1:18082 RELAY_INTERNAL_ADDR=127.0.0.1:18092 \
  RELAY_SIBLINGS=127.0.0.1:18091 RELAY_STATIC_DIR="$static_dir" "$bin" & pids+=($!)
"$bin" dev-proxy 127.0.0.1:18080 m-a=127.0.0.1:18081 m-b=127.0.0.1:18082 & pids+=($!)
for port in 18080 18081 18082; do
  for _ in $(seq 50); do curl -s -o /dev/null "http://127.0.0.1:$port/healthz" && break; sleep 0.1; done
done

if [[ ${1:-} != --smoke ]]; then
  echo "relay-local: proxy http://127.0.0.1:18080  (m-a :18081, m-b :18082); Ctrl-C to stop"
  # Stop with the first process that exits, or on a signal. A bare `wait` once outlived its
  # relays and spun at full CPU for hours; this loop sleeps and always ends with them.
  trap 'exit 143' TERM INT HUP
  while :; do
    for pid in "${pids[@]}"; do kill -0 "$pid" 2>/dev/null || exit 0; done
    sleep 1
  done
fi

ws_headers=(-H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13'
            -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==')
room=$(curl -sf -X POST http://127.0.0.1:18081/api/rooms | sed 's/.*"room":"\([0-9A-Z]*\)".*/\1/')
echo "smoke: created room $room on m-a"
echo "smoke: m-a owns it: $(curl -s "http://127.0.0.1:18091/internal/owns?room=$room")"
echo "smoke: m-b direct join answers: $(curl -s -o /dev/null -D - "${ws_headers[@]}" \
  "http://127.0.0.1:18082/ws?room=$room" | grep -iE '^(HTTP|fly-replay)' | tr -d '\r' | tr '\n' ' ')"
for i in 1 2; do
  echo "smoke: join $i via proxy: $(curl -s -o /dev/null -D - -m 2 "${ws_headers[@]}" \
    "http://127.0.0.1:18080/ws?room=$room" | head -1 | tr -d '\r')"
done
echo "smoke: m-a health: $(curl -s http://127.0.0.1:18081/healthz)"
echo "smoke: SIGTERM m-a (no match running) ..."
kill -TERM "${pids[0]}"; wait "${pids[0]}" && echo "smoke: m-a exited cleanly"

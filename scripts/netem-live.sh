#!/usr/bin/env bash
# Live Trial input latency over real kernel TCP with emulated delay and loss, no root and no
# human in the loop (AGENTS rule 14; docs/handoff/live-trial.md "Real TCP measurement").
#
#   scripts/netem-live.sh [--rtt MS] [--jitter MS] [--loss PCT] [--seats N] [--secs S] [--map M]
#                         [--sender client|dense] [--matrix]
#
# --matrix runs RTT 40 and 100 ms at 0, 1 and 2.5 % loss side by side, each in its own network
# namespace, so the six rows take as long as one. --sender client (the default) sends as the game
# does; dense sends every tick, as it did before SIM 34 and in older published tables.
#
# An unprivileged user + network namespace gets its own loopback with `tc netem`: every packet
# on it is delayed by RTT/2 (both directions cross loopback) and dropped with the given
# probability, so the kernel's real TCP recovery (RACK/TLP, RTO) runs. Inside it: one relay, then
# `artificers-cli live-probe` with N seats, which prints confirmed-delay percentiles and bundle
# gap counts. RELAY_BIN=path runs another relay build (e.g. an older one for a before/after).
#
# Preflight: netem lives in the `sch_netem` kernel module, which a user namespace cannot load.
set -euo pipefail
cd "$(dirname "$0")/.."

rtt=40 jitter=0 loss=0 seats=2 secs=30 map=crystal_conduit sender=client matrix=
while [[ $# -gt 0 ]]; do
  case $1 in
    --rtt) rtt=$2; shift 2 ;;
    --jitter) jitter=$2; shift 2 ;;
    --loss) loss=$2; shift 2 ;;
    --seats) seats=$2; shift 2 ;;
    --secs) secs=$2; shift 2 ;;
    --map) map=$2; shift 2 ;;
    --sender) sender=$2; shift 2 ;;
    --matrix) matrix=1; shift ;;
    *) echo "netem-live: unknown flag $1" >&2; exit 2 ;;
  esac
done

if ! grep -q '^sch_netem ' /proc/modules; then
  echo "netem-live: the sch_netem kernel module is not loaded, and a user namespace cannot load it." >&2
  echo "netem-live: ask the machine's administrator to run 'modprobe sch_netem' (or add it to boot.kernelModules)." >&2
  exit 3
fi

if [[ -z ${IN_NIX_SHELL:-} ]]; then exec nix develop .#headless --command "$0" "$@" \
  --rtt "$rtt" --jitter "$jitter" --loss "$loss" --seats "$seats" --secs "$secs" --map "$map" \
  --sender "$sender" ${matrix:+--matrix}; fi

target=${CARGO_TARGET_DIR:-target}
cargo build -q --release -j "${CI_JOBS:-2}" -p relay -p harness --features harness/online \
  --bin relay --bin artificers-cli
relay=$target/release/relay
cli=$target/release/artificers-cli
iproute=$(nix build --no-link --print-out-paths nixpkgs#iproute2)/bin
half_jitter=$((jitter / 2))

# One row: `row RTT LOSS`.
row() {
  env RELAY_BIN="${RELAY_BIN:-}" unshare --user --map-root-user --net bash -s -- "$relay" "$cli" "$iproute" \
    "$(($1 / 2))" "$half_jitter" "$2" "$seats" "$secs" "$map" "$sender" <<'INNER'
set -euo pipefail
relay=$1 cli=$2 ip=$3 half=$4 half_jitter=$5 loss=$6 seats=$7 secs=$8 map=$9 sender=${10}
"$ip/ip" link set lo up
if [[ $half_jitter -gt 0 ]]; then
  "$ip/tc" qdisc add dev lo root netem delay "${half}ms" "${half_jitter}ms" loss "${loss}%"
else
  "$ip/tc" qdisc add dev lo root netem delay "${half}ms" loss "${loss}%"
fi
echo "netem-live: $("$ip/tc" qdisc show dev lo)"
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT
# One relay and no proxy: every hop on loopback pays the netem delay, so a proxy in the path
# would double the round trip. (Fly's proxy sits next to the relay, not across the network.)
RELAY_MACHINE_ID=m-a RELAY_ADDR=127.0.0.1:18081 RELAY_INTERNAL_ADDR=127.0.0.1:18091 \
  RELAY_STATIC_DIR=/nonexistent "${RELAY_BIN:-$relay}" >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 100); do
  (exec 3<>/dev/tcp/127.0.0.1/18081) 2>/dev/null && break
  sleep 0.1
done
"$cli" live-probe http://127.0.0.1:18081 --seats "$seats" --secs "$secs" --map "$map" --sender "$sender"
INNER
}

if [[ -z $matrix ]]; then
  row "$rtt" "$loss"
  exit
fi
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
pids=() names=()
for r in 40 100; do
  for l in 0 1 2.5; do
    row "$r" "$l" >"$out/$r-$l" 2>&1 & pids+=($!) names+=("$r-$l")
  done
done
failed=0
for i in "${!pids[@]}"; do
  wait "${pids[$i]}" || failed=1
  echo "== RTT ${names[$i]%-*} ms, loss ${names[$i]#*-} %"
  grep -v '^netem-live: qdisc' "$out/${names[$i]}" || true
done
exit "$failed"

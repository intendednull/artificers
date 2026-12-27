#!/usr/bin/env bash
# Shows on the live site that a quiet match keeps its connections and that the Machines then stop
# by themselves:
#
#   scripts/idle-proof.sh TOKEN_PATH [MINUTES]     (run inside `nix develop .#headless`)
#
# 1. Both Machines must be awake. Right after a deploy they are; otherwise a plain page request to
#    each wakes them, as any visitor does.
# 2. Two players hold a quiet match for MINUTES (default 20). Any disconnect fails.
# 3. Everyone leaves, and every Machine must stop with exit code 0 and without being told to.
#
# It only reads Machine states: it never starts, stops or changes one. The app's token is given by
# path. The app needs RELAY_IDLE_EXIT_SECS and `auto_stop_machines = "off"`.
set -euo pipefail
cd "$(dirname "$0")/.."
app=artificers token=${1:?usage: idle-proof.sh TOKEN_PATH [MINUTES]} minutes=${2:-20}
[[ -r $token ]] || { echo "idle-proof: cannot read the token file" >&2; exit 2; }
url=${IDLE_PROOF_URL:-https://artificers.fly.dev} # another address only to test this script
say() { echo "[$(date -u +%H:%M:%SZ)] $*"; }
machines() { FLY_API_TOKEN="$(cat "$token")" flyctl machines list --app "$app" --json; }
states() { machines | jq -r 'sort_by(.id) | map("\(.id) \(.state)") | join(", ")'; }
all_are() { machines | jq -e --arg s "$1" 'length >= 2 and all(.[]; .state == $s)' >/dev/null; }

log=$(mktemp); test_pid=
trap '[[ -n $test_pid ]] && kill "$test_pid" 2>/dev/null; rm -f "$log"' EXIT
# Built first, so that the Machines don't fall asleep meanwhile.
cargo nextest run -p relay --features net/wss --run-ignored only --no-run >/dev/null

for id in $(machines | jq -r '.[] | select(.state != "started") | .id'); do
  curl -s -o /dev/null -m 20 -H "fly-force-instance-id: $id" "$url/healthz" || true
done
for _ in $(seq 10); do all_are started && break; sleep 2; done
say "start: $(states)"
all_are started || { echo "idle-proof: FAIL: not every Machine is awake; run it right after a deploy" >&2; exit 1; }
began=$(date +%s)

RELAY_URL=$url QUIET_SECS=$((minutes * 60)) cargo nextest run -p relay --features net/wss --run-ignored only \
  --no-capture -E 'test(quiet_match)' >"$log" 2>&1 &
test_pid=$!
last=
while kill -0 "$test_pid" 2>/dev/null; do
  now=$(states || echo "states unreadable")
  [[ $now == "$last" ]] || say "$now"
  last=$now
  sleep 15
done
if ! wait "$test_pid"; then
  test_pid=
  grep -A2 -E "panicked|min, turn" "$log" | tail -8 | cut -c1-600
  say "at the end: $(states)"
  echo "idle-proof: FAIL: the quiet match did not hold, see above" >&2; exit 1
fi
test_pid=
say "$(grep 'no connection dropped' "$log")"

# No request from here on: it would wake a Machine. An abandoned room lives 150 s, then 300 s idle.
left=$(date +%s)
until all_are stopped; do
  (($(date +%s) - left < 900)) || { say "$(states)"; echo "idle-proof: FAIL: still awake 15 minutes after everyone left" >&2; exit 1; }
  sleep 15
done
say "all stopped $(($(date +%s) - left)) s after everyone left"
# Fly leaves out an exit code of 0 and a requested stop of false.
exits=$(machines | jq -c --argjson from "$((began * 1000))" '.[] | {id, exit: ([.events[]? | select(.type == "exit" and .timestamp >= $from)][0]
  | select(.request.exit_event) | {at: (.timestamp / 1000 | todate), code: (.request.exit_event.exit_code // 0),
     told_to: (.request.exit_event.requested_stop // false)})}')
echo "$exits"
jq -es 'length >= 2 and all(.[]; .exit.code == 0 and .exit.told_to == false)' <<<"$exits" >/dev/null || {
  echo "idle-proof: FAIL: a Machine did not stop by itself with exit code 0" >&2; exit 1; }
echo "idle-proof: PASS"

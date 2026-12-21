#!/usr/bin/env bash
# Live Trial input delay against production from another Fly region, no human in the loop
# (AGENTS rule 14; docs/handoff/live-trial.md "Measuring Live input delay without a human").
#
#   scripts/live-probe-remote.sh REGION [SECONDS] [SEATS]
#
# Builds a static `artificers-cli`, runs `artificers-cli live-probe https://artificers.fly.dev` on one
# short-lived light Fly Machine in REGION (e.g. iad for the eastern US, fra for Europe) through
# `fly-dispatch compute run`, prints the probe's summary (confirmed delay p50/p95/p99, bundle gaps
# and cadence), and checks that no host of the job is left up. A Machine and not a Sprite because
# only Machines take a region. Cost: a light Machine for about SECONDS + 2 minutes.
set -euo pipefail
cd "$(dirname "$0")/.."

region=${1:?usage: scripts/live-probe-remote.sh REGION [SECONDS] [SEATS]}
secs=${2:-300}
seats=${3:-2}
url=${LIVE_PROBE_URL:-https://artificers.fly.dev}
job="lp-${region}-$(date +%s)"
target=${CARGO_TARGET_DIR:-target}

if [[ -z ${IN_NIX_SHELL:-} ]]; then
  nix develop .#headless --command env CARGO_TARGET_DIR="$target" cargo build -q --release \
    -j "${CI_JOBS:-2}" --target x86_64-unknown-linux-musl -p harness --features online --bin artificers-cli
else
  cargo build -q --release -j "${CI_JOBS:-2}" --target x86_64-unknown-linux-musl -p harness \
    --features online --bin artificers-cli
fi
bin=$target/x86_64-unknown-linux-musl/release/artificers-cli
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp "$bin" "$stage/artificers-cli"

timeout_min=$(( secs / 60 + 10 ))
echo "live-probe-remote: job $job in $region, $seats seats for ${secs}s against $url" >&2
set +e
fly-dispatch compute run --job "$job" --count 1 --backend machine --profile light --region "$region" \
  --ttl "$(( timeout_min + 10 ))m" --timeout "${timeout_min}m" --json \
  --push "$stage/artificers-cli:/tmp" \
  -- "/tmp/artificers-cli live-probe $url --seats $seats --secs $secs" > "$stage/run.json"
rc=$?
set -e
python3 - "$stage/run.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
data = d.get("data") or {}
for h in data.get("hosts", []):
    print(f"host {h.get('host')} exit {h.get('exit_code')} {h.get('error_code') or ''}".rstrip())
    log = h.get("log")
    lines = open(log).read().splitlines() if log else (h.get("log_tail") or [])
    for line in lines:
        if line.startswith("NETEM") or line.lstrip().startswith("seat "):
            print(line)
if not d.get("ok"):
    print("error:", json.dumps(d.get("error"))[:400])
for k in ("hosts_kept", "hosts_left_up"):
    if data.get(k):
        print(f"WARNING {k}: {data[k]} teardown: {json.dumps(data.get('teardown'))[:300]}")
PY
left=$(fly-dispatch compute ls --job "$job" --json 2>/dev/null | python3 -c 'import json,sys
try: print(json.load(sys.stdin).get("data",{}).get("hosts_up",0))
except Exception: print("?")')
echo "live-probe-remote: hosts still up for $job: $left" >&2
exit "$rc"

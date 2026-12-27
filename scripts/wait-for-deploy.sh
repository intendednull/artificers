#!/usr/bin/env bash
# wait-for-deploy.sh OLD: returns once the newest deployment of main has succeeded and the live site serves another client
# file than OLD (a name such as client-0123456789abcdef). Needs gh with read access, reads only public pages.
set -euo pipefail
old=$1 site=https://artificers.fly.dev repo=${GITHUB_REPOSITORY:-intendednull/artificers}
end=$((SECONDS + ${WAIT_S:-2400}))
client() { curl -fsS --max-time 20 "$site/" | grep -oE 'client-[0-9a-f]+' | sort -u | head -1 || true; }
late() { [ $SECONDS -lt $end ] || { echo "::error::$1"; exit 1; }; }
while :; do
  read -r status result sha < <(gh run list -R "$repo" --workflow deploy.yml --branch main --limit 1 \
    --json status,conclusion,headSha --jq '.[0] | "\(.status) \(.conclusion | if . == "" then "-" else . end) \(.headSha[0:8])"') || true
  [ "${status:-}" = completed ] && break
  late "no deployment of main finished in time"
  sleep 20
done
echo "deployment of $sha: $result"
[ "$result" = success ] || { echo "::error::the deployment of $sha ended with $result"; exit 1; }
# Two servers answer in turn, and one may still be the old one: the new name has to come six times in a row.
name='' same=0
while [ $same -lt 6 ]; do
  now=$(client)
  if [ -n "$now" ] && [ "$now" != "$old" ] && [ "$now" = "$name" ]; then same=$((same + 1)); else same=0; name=$now; fi
  late "the site still serves ${now:-nothing} (before the deployment: $old)"
  sleep 3
done
curl -fsS --max-time 20 "$site/healthz"
echo "the site serves $name (before: $old)"

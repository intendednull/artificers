#!/usr/bin/env bash
# wait-for-deploy.sh [COMMIT]: returns once the deployment of COMMIT (default: the newest one on main) has succeeded and
# the live site answers. Fails if there is none, if it failed, or if a later one has replaced it. Prints the whole commit
# and, on a runner, hands it on as the output `commit`. Needs gh with read access; reads public pages only.
set -euo pipefail
site=https://artificers.fly.dev repo=${GITHUB_REPOSITORY:-intendednull/artificers} want=${1:-main}
end=$((SECONDS + ${WAIT_S:-2700})) appear=$((SECONDS + ${APPEAR_S:-300}))
fail() { echo "::error::$1"; exit 1; }
[[ $want =~ ^(main|[0-9a-f]{7,40})$ ]] || fail "not a commit: 7 to 40 characters of its hash, or nothing for the newest on main"
commit=$(gh api "repos/$repo/commits/$want" --jq .sha 2>/dev/null) || fail "GitHub doesn't know the commit $want"
runs() { gh run list -R "$repo" --workflow deploy.yml --branch main --limit 1 --json databaseId,status,conclusion,headSha "$@"; }
while :; do
  # A request that fails counts as no answer yet.
  read -r id status result < <(runs --commit "$commit" --jq '.[0] // empty | "\(.databaseId) \(.status) \(.conclusion)"' || true) || true
  [ "${status:-}" = completed ] && break
  [ -n "${id:-}" ] || [ $SECONDS -lt $appear ] || fail "no deployment of ${commit:0:8}: only the last commit of a push to main gets one"
  [ $SECONDS -lt $end ] || fail "the deployment of ${commit:0:8} (run ${id:-none}) didn't finish in time"
  sleep "${EVERY_S:-20}"
done
[ "$result" = success ] || fail "the deployment of ${commit:0:8} (run $id) ended with $result"
read -r last lastid < <(runs --status success --jq '.[0] | "\(.headSha) \(.databaseId)"')
[ "$last" = "$commit" ] || fail "the site has a later version by now: ${last:0:8} (run $lastid)"
# Two servers may answer in turn.
for _ in 1 2 3 4; do curl -fsS --max-time 20 "$site/healthz" >/dev/null || fail "the site doesn't answer"; sleep 1; done
file=$(curl -fsS --max-time 20 "$site/" | grep -oE 'client-[0-9a-f]+\.js' | sort -u | tr '\n' ' ')
echo "live: $commit (deployment $id), client file $file"
[ -z "${GITHUB_OUTPUT:-}" ] || echo "commit=$commit" >>"$GITHUB_OUTPUT"

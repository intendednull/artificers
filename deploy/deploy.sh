#!/usr/bin/env bash
# Deploys the relay + static client to Fly.io (tech §4.5, docs/deploy-conventions.md).
#
#   deploy/deploy.sh --org ORG --app APP --token-path PATH --i-have-the-gate [--dry-run]
#
# FLY_ORG, FLY_APP and TOKEN_PATH may come from the environment instead of the flags. The token
# is read from TOKEN_PATH (a file outside the repo, not world-readable) and handed to flyctl
# only; the user-wide flyctl login is never used. Nothing runs without --i-have-the-gate, which
# asserts that the Concierge and the operator have approved this deploy (the gate in
# docs/deploy-conventions.md). --dry-run (allowed without the gate) stages the artefacts and
# prints the flyctl commands without contacting Fly or reading the token.
#
# Artefacts are built in the Nix shell, never in the image: scripts/stage-deploy.sh --stage-only
# (static musl relay + release web build with .br siblings into deploy/stage/). Verify the image
# locally first with scripts/stage-deploy.sh --smoke.
set -euo pipefail
cd "$(dirname "$0")/.."

org=${FLY_ORG:-} app=${FLY_APP:-} token_path=${TOKEN_PATH:-} gate= dry=
while [[ $# -gt 0 ]]; do
  case $1 in
    --org) org=${2:?}; shift 2 ;;
    --app) app=${2:?}; shift 2 ;;
    --token-path) token_path=${2:?}; shift 2 ;;
    --i-have-the-gate) gate=1; shift ;;
    --dry-run) dry=1; shift ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "deploy: unknown argument $1" >&2; exit 2 ;;
  esac
done

if [[ -z $gate && -z $dry ]]; then
  echo "deploy: refusing: the deploy gate (docs/deploy-conventions.md) needs Concierge and" >&2
  echo "        operator approval; pass --i-have-the-gate only once it is open." >&2
  exit 3
fi
missing=()
[[ -n $org ]] || missing+=(FLY_ORG/--org)
[[ -n $app ]] || missing+=(FLY_APP/--app)
[[ -n $token_path ]] || missing+=(TOKEN_PATH/--token-path)
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "deploy: missing ${missing[*]}" >&2; exit 2
fi
if [[ -z $dry ]]; then
  token_path=$(realpath "$token_path")
  if [[ ! -r $token_path ]]; then
    echo "deploy: token file $token_path is not readable" >&2; exit 2
  fi
  if [[ ! $(stat -L -c %a "$token_path") =~ ^[0-7]?[0-7]00$ ]]; then
    echo "deploy: token file $token_path is readable by group or others; chmod 600 it" >&2
    exit 2
  fi
  case $(realpath "$token_path") in
    "$(pwd)"/*) echo "deploy: token file must live outside the repo" >&2; exit 2 ;;
  esac
fi

scripts/stage-deploy.sh --stage-only
echo "deploy: staged for org $org, app $app"

# --local-only: the image only COPYs pre-built static artefacts, so build it with the local Docker and push
# to registry.fly.io/<app>; an app-pinned token cannot use Fly's org-level Depot/remote builders (401).
# Run from deploy/ with "." as the build context, so --config, --dockerfile, fly.toml's [build]
# dockerfile and the Dockerfile's COPY stage/... all resolve against the same directory whichever
# way flyctl resolves relative paths (cwd vs WORKING_DIRECTORY). target/ is never uploaded.
cmd=(flyctl deploy . --app "$app" --config fly.toml --dockerfile Dockerfile
     --local-only --strategy rolling)
if [[ -n $dry ]]; then
  [[ -n $gate ]] && g=asserted || g="not asserted"
  echo "deploy: dry run (gate $g); would check that $app belongs to $org, start its machines, then run:"
  echo "  (cd deploy && FLY_API_TOKEN=\"\$(cat $token_path)\" ${cmd[*]})"
  exit 0
fi
# The app must already exist in the named org (created by the operator; never here).
if ! FLY_API_TOKEN="$(cat "$token_path")" flyctl apps list --org "$org" --json \
    | jq -e --arg a "$app" 'any(.[]; .Name == $a)' >/dev/null; then
  echo "deploy: app $app not found in org $org" >&2; exit 2
fi
# Start every Machine of this app first, so a draining Machine can hand its rooms to a running
# sibling during the rolling deploy (tech §4.5 handoff; stopped Machines are not on 6PN). Approved
# by the Concierge 2026-12-12: this app only, deploy window only; min_machines_running stays 0, so
# they stop again when idle afterwards. A failed start is a warning: the deploy still works, only without
# a handoff target (rooms then run to kill_timeout as before).
ids=$(FLY_API_TOKEN="$(cat "$token_path")" flyctl machines list --app "$app" --json | jq -r '.[].id')
for id in $ids; do
  if ! FLY_API_TOKEN="$(cat "$token_path")" flyctl machine start "$id" --app "$app" >/dev/null 2>&1; then
    echo "deploy: warning: could not start machine $id (already started?)" >&2
  fi
done
echo "deploy: machines started for the handoff window: $(echo $ids | wc -w)"
cd deploy
FLY_API_TOKEN="$(cat "$token_path")" "${cmd[@]}"

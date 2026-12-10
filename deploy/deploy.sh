#!/usr/bin/env bash
# Deploys the relay + static client to Fly.io (tech §4.5, docs/deploy-conventions.md).
#
#   deploy/deploy.sh --org ORG --app APP --token-path PATH --i-have-the-gate [--dry-run]
#
# FLY_ORG, FLY_APP and TOKEN_PATH may come from the environment instead of the flags. The token
# is read from TOKEN_PATH (a file outside the repo, not world-readable) and handed to flyctl
# only; the user-wide flyctl login is never used. Nothing runs without --i-have-the-gate, which
# asserts that the Concierge and the operator have approved this deploy (the gate in
# docs/deploy-conventions.md). --dry-run stages the artefacts and prints the flyctl command
# without contacting Fly.
#
# Prebuilt inputs (built in the Nix shell, never in the image):
#   RELAY_BIN  default target/x86_64-unknown-linux-musl/release/relay
#              (cargo build --release -p relay --target x86_64-unknown-linux-musl)
#   DIST       default dist   (trunk build --release --cargo-profile web, then brotli)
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
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "deploy: unknown argument $1" >&2; exit 2 ;;
  esac
done

if [[ -z $gate ]]; then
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
if [[ ! -r $token_path ]]; then
  echo "deploy: token file $token_path is not readable" >&2; exit 2
fi
if [[ $(stat -c %a "$token_path") =~ [0-7][0-7][1-7]$ ]]; then
  echo "deploy: token file $token_path is world-accessible; chmod 600 it" >&2; exit 2
fi
case $(realpath "$token_path") in
  "$(pwd)"/*) echo "deploy: token file must live outside the repo" >&2; exit 2 ;;
esac

relay_bin=${RELAY_BIN:-target/x86_64-unknown-linux-musl/release/relay}
dist=${DIST:-dist}
[[ -x $relay_bin ]] || { echo "deploy: no relay binary at $relay_bin" >&2; exit 2; }
[[ -f $dist/index.html ]] || { echo "deploy: no web build at $dist/" >&2; exit 2; }

stage=deploy/stage
rm -rf "$stage"
mkdir -p "$stage"
cp "$relay_bin" "$stage/relay"
cp -r "$dist" "$stage/dist"
echo "deploy: staged $(du -sh "$stage" | cut -f1) in $stage (org $org, app $app)"

cmd=(flyctl deploy deploy --app "$app" --config deploy/fly.toml --dockerfile deploy/Dockerfile
     --remote-only --strategy rolling)
if [[ -n $dry ]]; then
  echo "deploy: dry run; would check that $app belongs to $org, then run:"
  echo "  FLY_API_TOKEN=\"\$(cat $token_path)\" ${cmd[*]}"
  exit 0
fi
# The app must already exist in the named org (created by the operator; never here).
if ! FLY_API_TOKEN="$(cat "$token_path")" flyctl apps list --org "$org" --json \
    | jq -e --arg a "$app" 'any(.[]; .Name == $a)' >/dev/null; then
  echo "deploy: app $app not found in org $org" >&2; exit 2
fi
FLY_API_TOKEN="$(cat "$token_path")" "${cmd[@]}"

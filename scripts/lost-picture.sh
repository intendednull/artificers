#!/usr/bin/env bash
# The browser takes the picture away in the middle of an online match: every case, on a desktop and a 667x375 phone.
# Needs a web build (trunk build, or DIST=<folder>) and starts its own local relays.
#
#   scripts/lost-picture.sh                    everything, about 40 minutes
#   scripts/lost-picture.sh turns|live|watching|tabs   one group; they can run on separate machines
#   scripts/lost-picture.sh live-late          one match, by its name below
#
# Pictures and logs go to SHOTS (default target/lost-picture). See scripts/lost-picture-walk.mjs for what each part checks.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${IN_NIX_SHELL:-} ]]; then exec nix develop .#browser --command "$0" "$@"; fi
want=${1:-all}
out=${SHOTS:-target/lost-picture}
phone=(--mobile --size 667x375)
ran=0 failed=0
walk() { # group, name, arguments
  local group=$1 name=$1-$2
  shift 2
  [[ $want == all || $want == "$group" || $want == "$name" ]] || return 0
  ran=$((ran + 1))
  mkdir -p "$out/$name"
  echo "== $name"
  # Once in a while the bots end the match before the player is out of it, and there is nothing to return to. Only
  # that plays again, at most twice; every other failure counts at once.
  for try in 1 2 3; do
    if timeout 15m node scripts/ui-walk.mjs "$@" ${DIST:+--dist "$DIST"} --shots "$out/$name" 2>&1 | tee "$out/$name.log"; then return 0; fi
    grep -q 'PLAY AGAIN: ' "$out/$name.log" || break
    echo "== $name: match $try ended too early"
  done
  failed=$((failed + 1))
  echo "== $name FAILED"
}
turns=(--e2e --lost-picture)
live=(--e2e --live --lost-picture)
watch=(--watching --lost-picture watching)
walk turns desktop "${turns[@]}" recovery
walk turns phone "${turns[@]}" recovery "${phone[@]}"
walk turns forever "${turns[@]}" forever
walk turns forever-phone "${turns[@]}" forever "${phone[@]}"
walk turns host "${turns[@]}" host
walk turns out "${turns[@]}" out
walk live desktop "${live[@]}" recovery
walk live phone "${live[@]}" recovery "${phone[@]}"
walk live forever "${live[@]}" forever
walk live forever-phone "${live[@]}" forever "${phone[@]}"
walk live host "${live[@]}" host
walk live late "${live[@]}" late
walk watching turns "${watch[@]}"
walk watching turns-phone "${watch[@]}" "${phone[@]}"
walk watching live "${watch[@]}" --live
walk watching live-phone "${watch[@]}" --live "${phone[@]}"
walk watching gave-up --watching --lost-picture gave-up
walk watching gave-up-live-phone --watching --live --lost-picture gave-up "${phone[@]}"
walk tabs turns --watching --lost-picture one-tab
walk tabs back --watching --lost-picture way-back
walk tabs back-phone --watching --lost-picture way-back "${phone[@]}"
walk tabs trouble --watching --lost-picture way-back-trouble
walk tabs races --watching --lost-picture tab-races
walk tabs live-phone --watching --live --lost-picture one-tab "${phone[@]}"
((ran)) || { echo "Unknown case: $want"; exit 2; }
echo "lost-picture: $((ran - failed)) of $ran passed"
((failed == 0))

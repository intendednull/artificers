#!/usr/bin/env bash
set -eu
export DISPLAY=:89 LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=4
"$XVFB" :89 -screen 0 1600x1000x24 -nolisten tcp &
sleep 2
sed -e "/if (style === 'turns') await select/a\  await click('btn.lobby.toggle_rules'); await select('select.lobby.turn_timer', 'Unlimited'); await click('btn.lobby.toggle_rules');" -e '/^    let st, turn =/r scripts/gas-film/cost.js' scripts/perf-match.mjs > cost.mjs
for tag in old1 new1 new2 old2 new3 old3 old4 new4; do
  timeout 200 node cost.mjs --dist "${tag%?}" --style turns --seats 6 --size 667x375 --profile 0 --map 'The Powder Mill' --out "measurements/$tag"
done

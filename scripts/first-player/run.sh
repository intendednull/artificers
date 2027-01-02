#!/usr/bin/env bash
# run.sh OUT STORY: one story with two seats, or four to watch on out/dist and out/relay. In the flake's browser shell.
set -euo pipefail
cd "$(dirname "$0")/../.."
story=$2 out=$(mkdir -p "$1" && cd "$1" && pwd)
[[ -f scripts/first-player/$story.py ]] || { echo "no story $story"; exit 2; }
if [[ $story == v45pair* ]]; then   # out/ and old/ are two versions: in turn on this one machine, a new browser each time
  chmod +x out/relay old/relay; mv out pair-new; mv old pair-old; n=0
  for maps in "Gallows Bridges|The Belltower Foundry" "The Belltower Foundry|Cinder Rail" "Gallows Bridges|Sunken Orchard|The Belltower Foundry"; do for v in old new; do n=$((n+1))
    ln -sfn "pair-$v" out
    WAY45=twomaps VERSION45=$v MAP45="$maps" ROUND45=9 MESA_SHADER_CACHE_DISABLE=true timeout 600 bash scripts/first-player/run.sh "$out/$n" v45one || echo "$v $maps broke off"
    sleep 2
  done; done
  cat "$out"/*/story.jsonl > "$out/story.jsonl"; exit 0
fi
if [[ $story == a49speed && -z ${VER49:-} ]]; then   # the same replay with two versions, in turn on this one machine
  chmod +x out/relay old/relay; mv out pair-new; mv old pair-old; n=0
  for v in new old new old old new; do n=$((n+1)); ln -sfn "pair-$v" out
    VER49=$v FILE49=$out/shared.artreplay timeout 700 bash scripts/first-player/run.sh "$out/$n" a49speed || echo "$n $v broke off"; sleep 2
  done
  cat "$out"/*/story.jsonl > "$out/story.jsonl"; exit 0
fi
if [[ $story == v45size* ]]; then   # the first mist on maps of three sizes, each in a new browser
  n=0; for m in "The Belltower Foundry" "Gallows Bridges" "Sunken Orchard" "Cinder Rail" "Gallows Bridges" "The Belltower Foundry"; do n=$((n+1))
    WAY45=mistonly MAP45="$m" ROUND45=$n MESA_SHADER_CACHE_DISABLE=true timeout 400 bash scripts/first-player/run.sh "$out/$n" v45one || echo "$m broke off"
    sleep 2
  done
  cat "$out"/*/story.jsonl > "$out/story.jsonl"; exit 0
fi
if [[ $story == v45fix* ]]; then   # both scenes three times, each in a new browser, and no shader kept from the run before
  for i in 1 2 3; do for w in plain mistfirst; do
    WAY45=$w ROUND45=$i MESA_SHADER_CACHE_DISABLE=true timeout 600 bash scripts/first-player/run.sh "$out/$w$i" v45one || echo "$w$i broke off"
    sleep 2
  done; done
  cat "$out"/*/story.jsonl > "$out/story.jsonl"; exit 0
fi
export RELAY_BIN=$PWD/out/relay RELAY_STATIC_DIR=$PWD/out/dist ARTIFICERS_NO_AUDIO=1 UI_WALK_MESA=1 LP_NUM_THREADS=4 LIBGL_ALWAYS_SOFTWARE=1 DISPLAY=:88
"${XVFB:-Xvfb}" :88 -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 & display=$!
sleep 2
first=(--seat "host=$out/host@1280x720"); [[ $story != visit ]] || { first=(); export RELAY_ORIGIN=https://artificers.fly.dev; }   # the live page, once
more=(); [[ $story != watch && $story != halfhour && $story != look2 && $story != look3 && $story != livewatch && $story != scout2 && $story != second* && $story != third* && $story != fourth* && $story != v45* && $story != a45* && $story != a46* && $story != a47* && $story != a48* && $story != a49* && $story != a50* && $story != a51* && $story != a52* && $story != a53* ]] || more=(--seat "theo=$out/theo@1280x720" --seat "ada=$out/ada@390x844" --cold theo --cold ada)
if [[ $story == v45old || $story == a51old ]]; then   # the old server and the old page first
  export OUT45=$PWD/out45 RELAY_ORIGIN=http://127.0.0.1:18080; mkdir -p out45; ln -sfn ../out out45/new; ln -sfn ../old out45/old; chmod +x old/relay
  RELAY_ADDR=127.0.0.1:18080 RELAY_INTERNAL_ADDR=127.0.0.1:18090 RELAY_MACHINE_ID=m-a RELAY_STATIC_DIR=$PWD/old/dist old/relay & echo $! > out45/relay.pid
  first=(--seat "host=$out/host@1280x720" --cold host)
fi
if [[ $story == a53* ]]; then export SHARE="theo=host ada=nina"; fi
node scripts/qa-seat.mjs "${first[@]}" --seat "nina=$out/nina@360x800" --cold nina "${more[@]}" >"$out/seats.log" 2>&1 & seats=$!
trap 'kill $seats $display 2>/dev/null || true' EXIT
for _ in $(seq 150); do grep -q 'qa-seat: ready' "$out/seats.log" && break; kill -0 $seats || { cat "$out/seats.log"; exit 1; }; sleep 2; done
timeout 3000 python3 -u "scripts/first-player/$story.py" "$out"

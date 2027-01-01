#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true ]] || { echo 'Hosted runner only'; exit 2; }
mkdir -p pictures
here=scripts/other-browsers
cp "$here/budget.html" "$here/triangle.html" out/dist/
python3 - <<'PY'
from pathlib import Path
import os
files=['capture.js']
if os.environ['BROWSER']=='ios' or os.environ.get('SUITE')=='memory':
    files+=['memory.js','draws.js']
probe='\n'.join((Path('scripts/other-browsers') / name).read_text() for name in files)
for file in ['triangle.html','index.html']:
    p=Path('out/dist') / file
    p.write_text(p.read_text().replace('<script>', '<script>'+probe+'</script><script>', 1))
PY
if [[ $RUNNER_OS == macOS ]]; then
  if ! osascript -e 'set volume with output muted'; then
    devices=$(system_profiler SPAudioDataType)
    [[ $devices != *Output* ]] || exit 1
  fi
fi
if [[ ${SUITE:-} == memory ]]; then
  python3 "$here/serve.py" >pictures/sim-console.txt 2>&1 &
  if [[ $BROWSER == safari-memory ]]; then
    export BROWSER=safari
    sudo safaridriver --enable
    safaridriver -p 4444 > pictures/driver.log 2>&1 &
  else
    chromedriver --port=4444 >pictures/driver.log 2>&1 &
  fi
  sleep 3
  node "$here/memory.mjs"
  python3 "$here/summarize.py" pictures/sim-console.txt
  exit
fi
if [[ $BROWSER == ios ]]; then
  python3 "$here/serve.py" >pictures/sim-console.txt 2>&1 &
  UDID=$(xcrun simctl list devices available -j | python3 -c 'import json,sys
print(next(d["udid"] for k,v in sorted(json.load(sys.stdin)["devices"].items(), reverse=True) if "iOS" in k for d in v if d["name"].startswith("iPhone")))')
  defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool NO
  xcrun simctl bootstatus "$UDID" -b
  open -a Simulator --args -CurrentDeviceUDID "$UDID"
  xcrun simctl launch "$UDID" com.apple.mobilesafari
  sleep 4
  osascript -e 'tell application "Simulator" to activate' -e 'tell application "System Events" to key code 123 using command down' || true
  if [[ $SUITE == textures ]]; then
    xcrun simctl openurl "$UDID" 'http://127.0.0.1:18080/budget.html'
    for i in {1..75}; do
      grep -Eq 'ceiling|lost|failed' pictures/sim-console.txt && break
      sleep 1
    done
    xcrun simctl io "$UDID" screenshot pictures/textures.png
    tail -3 pictures/sim-console.txt
    grep -Eq 'ceiling|lost|failed' pictures/sim-console.txt
    exit
  fi
  for mode in all none targets screen; do
    xcrun simctl terminate "$UDID" com.apple.mobilesafari || true
    xcrun simctl openurl "$UDID" "http://127.0.0.1:18080/index.html?draw=$mode&simctl=1"
    for i in {1..65}; do
      grep -q "\"mode\":\"$mode\".*\"lost\":true" pictures/sim-console.txt && break
      sleep 1
    done
    xcrun simctl io "$UDID" screenshot "pictures/$mode.png"
  done
  grep '^{"mode"' pictures/sim-console.txt | tail -10
  grep -q '"mode":"all".*"ready":true' pictures/sim-console.txt || exit 1
  if grep -q '"mode":"all".*"lost":true' pictures/sim-console.txt; then exit 1; fi
  exit
fi
chmod +x out/relay
RELAY_ADDR=127.0.0.1:18080 RELAY_INTERNAL_ADDR=127.0.0.1:18091 RELAY_STATIC_DIR=out/dist out/relay >/dev/null 2>&1 &
relay=$!
if [[ $BROWSER == safari ]]; then
  sudo safaridriver --enable
  safaridriver -p 4444 > pictures/driver.log 2>&1 &
else
  export DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1
  "$XVFB" :99 -screen 0 1600x1000x24 -ac -nolisten tcp &
  if [[ $BROWSER == firefox ]]; then
    export PULSE_SERVER="unix:$RUNNER_TEMP/silent.sock" PULSE_SINK=silent
    nix shell --inputs-from . nixpkgs#pulseaudio -c pulseaudio -n --daemonize=yes --exit-idle-time=-1 \
      -L "module-native-protocol-unix socket=$RUNNER_TEMP/silent.sock" -L 'module-null-sink sink_name=silent'
    nix shell --inputs-from . nixpkgs#firefox nixpkgs#geckodriver -c geckodriver --port 4444 >pictures/driver.log 2>&1 &
  else
    nix shell --inputs-from . nixpkgs#chromium nixpkgs#chromedriver -c chromedriver --port=4444 >pictures/driver.log 2>&1 &
  fi
fi
driver=$!
trap 'kill "$driver" "$relay" 2>/dev/null || true' EXIT
for i in {1..180}; do
  curl -sf http://127.0.0.1:4444/status >/dev/null && break
  kill -0 "$driver" || { tail pictures/driver.log; exit 1; }
  sleep 1
done
mkdir -p "pictures/$BROWSER"
node "$here/walk.mjs" 2>&1 | tee "pictures/$BROWSER/report.txt"

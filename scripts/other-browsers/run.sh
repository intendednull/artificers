#!/usr/bin/env bash
set -euo pipefail
mkdir -p pictures
here=scripts/other-browsers
cp "$here/triangle.html" out/dist/
python3 - <<'PY'
from pathlib import Path
probe = Path('scripts/other-browsers/memory.js').read_text()+Path('scripts/other-browsers/capture.js').read_text()
for file in ['triangle.html','index.html']:
    p = Path('out/dist') / file
    p.write_text(p.read_text().replace('<script>', '<script>'+probe+'</script><script>', 1))
PY

if [[ $BROWSER == firefox ]]; then
  export DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1
  "$XVFB" :99 -screen 0 1600x1000x24 -ac -nolisten tcp &
  chmod +x out/relay
  RELAY_ADDR=127.0.0.1:18080 RELAY_INTERNAL_ADDR=127.0.0.1:18091 RELAY_STATIC_DIR=out/dist out/relay >/dev/null 2>&1 &
  nix shell --inputs-from . nixpkgs#firefox nixpkgs#geckodriver -c geckodriver --port 4444 >pictures/driver.log 2>&1 &
else
  # Hosted Mac VMs may have no audio device.
  osascript -e 'set volume with output muted' || system_profiler SPAudioDataType | grep -qv 'Output'
  python3 "$here/serve.py" >pictures/sim-console.txt 2>&1 &
  if [[ $BROWSER == ios ]]; then
    UDID=$(xcrun simctl list devices available -j | python3 -c 'import json,sys
print(next(d["udid"] for k,v in sorted(json.load(sys.stdin)["devices"].items(), reverse=True) if "iOS" in k for d in v if d["name"].startswith("iPhone")))')
    defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool NO
    xcrun simctl bootstatus "$UDID" -b
    open -a Simulator --args -CurrentDeviceUDID "$UDID"
    xcrun simctl launch "$UDID" com.apple.mobilesafari
    sleep 4
    osascript -e 'tell application "Simulator" to activate' -e 'tell application "System Events" to key code 123 using command down' || true
    n=0
    for step in 'index.html?' 'index.html?dpr=1.414' 'index.html?dpr=1'; do
      xcrun simctl terminate "$UDID" com.apple.mobilesafari || true
      xcrun simctl openurl "$UDID" "http://127.0.0.1:18080/$step&simctl=1"
      sleep 40
      xcrun simctl io "$UDID" screenshot "pictures/sim-$((++n)).png"
    done
    grep -q 'sample' pictures/sim-console.txt
    grep -q 'true,false,false' pictures/sim-console.txt
    exit
  fi
  if [[ $BROWSER == chromium ]]; then
    chromedriver --port=4444 >pictures/chrome.log 2>&1 &
    sleep 2
    node "$here/memory.mjs"
    exit
  fi
  sudo safaridriver --enable
  safaridriver -p 4444 > pictures/driver.log 2>&1 &
fi
driver=$!
trap 'kill "$driver" 2>/dev/null || true' EXIT
run_walk() {
  for i in {1..180}; do
    curl -sf http://127.0.0.1:4444/status >/dev/null && break
    kill -0 "$driver" || { tail pictures/driver.log; return 1; }
    sleep 1
  done
  mkdir -p "pictures/$BROWSER"
  node scripts/other-browsers/walk.mjs 2>&1 | tee "pictures/$BROWSER/report.txt"
}
failed=0
run_walk || failed=1
if [[ $BROWSER == safari ]]; then
  kill "$driver" || true
  sleep 2
  export BROWSER=chromium
  chromedriver --port=4444 >pictures/chrome.log 2>&1 &
  driver=$!
  run_walk || failed=1
fi
exit "$failed"
